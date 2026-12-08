//! Mac updates authenticated by the studio key built into Scripter.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use super::macos_manifest::{Manifest, public_key, verify_manifest};
use craft_update::{Http, Stop};

const FEED: &str = match option_env!("SCRIPTER_MAC_FEED") {
    Some(value) => value,
    None => "https://github.com/MrHaumann/Scripter_Update/releases/download/mac-feed",
};
const INSTALLER: &str = include_str!("../../../../packaging/macos/install-verified-update.sh");

pub(super) struct Updater {
    bundle: PathBuf,
    key: [u8; 32],
    receiver: Option<Receiver<Result<Outcome, String>>>,
    available: Option<Manifest>,
    accepted: bool,
    next_check: Option<Instant>,
    ready: Option<Ready>,
    message: String,
}

struct Ready {
    work: tempfile::TempDir,
    manifest: Manifest,
}

enum Outcome {
    Checked(Option<Manifest>),
    Downloaded(Ready),
}

impl Updater {
    pub(super) fn bundled() -> Option<Self> {
        let key = public_key(option_env!("SCRIPTER_MAC_UPDATE_KEY")?)?;
        let current = std::env::current_exe().ok()?;
        let contents = current.parent()?.parent()?;
        let bundle = contents.parent()?;
        if contents.file_name()? != "Contents" || bundle.extension()? != "app" || current.file_name()? != "Scripter" {
            return None;
        }
        Some(Self {
            bundle: bundle.to_path_buf(),
            key,
            receiver: None,
            available: None,
            accepted: false,
            next_check: None,
            ready: None,
            message: String::new(),
        })
    }

    /// Returns true once per offer, so an automatic check can open the same dialog as a manual one.
    pub(super) fn tick(&mut self, ctx: &egui::Context, startup: bool, manual: bool) -> bool {
        let now = Instant::now();
        let check_due = startup || manual || self.next_check.is_some_and(|next| next <= now);
        let accepted = std::mem::take(&mut self.accepted).then(|| self.available.clone()).flatten();
        if self.receiver.is_none() && self.ready.is_none() && (accepted.is_some() || (check_due && self.available.is_none())) {
            let downloading = accepted.is_some();
            self.next_check = None;
            let (send, receive) = mpsc::sync_channel(1);
            let key = self.key;
            let repaint = ctx.clone();
            match std::thread::Builder::new().name("scripter-mac-update".into()).spawn(move || {
                let result = match accepted {
                    Some(manifest) => download(manifest).map(Outcome::Downloaded),
                    None => check(&key).map(Outcome::Checked),
                };
                let _ = send.send(result);
                repaint.request_repaint();
            }) {
                Ok(_) => {
                    self.receiver = Some(receive);
                    self.message = if downloading { "Henter opdateringen…" } else { "Søger efter opdateringer…" }.into();
                }
                Err(error) => {
                    self.message = format!("Opdateringstjekket kunne ikke starte. {error}");
                    self.next_check = Some(now + Duration::from_secs(300));
                }
            }
        }
        let Some(receiver) = &self.receiver else {
            if let Some(next) = self.next_check.filter(|_| self.available.is_none()) {
                ctx.request_repaint_after(next.saturating_duration_since(now));
            }
            return false;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err("Opdateringstjekket stoppede.".into()),
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_secs(1));
                return false;
            }
        };
        self.receiver = None;
        let offer = matches!(&result, Ok(Outcome::Checked(Some(_))));
        self.message = match result {
            Ok(Outcome::Checked(None)) => {
                self.next_check = Some(now + Duration::from_secs(3600));
                "Der er ingen nyere Mac-udgave tilgængelig.".into()
            }
            Ok(Outcome::Checked(Some(manifest))) => {
                self.available = Some(manifest);
                String::new()
            }
            Ok(Outcome::Downloaded(ready)) => {
                let message = format!("Scripter {} er hentet og installeres, når du afslutter appen.", ready.manifest.version);
                self.ready = Some(ready);
                self.available = None;
                message
            }
            Err(error) => {
                self.next_check = Some(now + Duration::from_secs(300));
                format!("Scripter kunne ikke gennemføre opdateringen. {error}")
            }
        };
        if let Some(next) = self.next_check.filter(|_| self.available.is_none()) {
            ctx.request_repaint_after(next.saturating_duration_since(now));
        }
        offer
    }

    pub(super) fn show(&mut self, ctx: &egui::Context, open: &mut bool) {
        let mut later = false;
        egui::Window::new("Søg efter opdateringer").open(open).collapsible(false).resizable(false).show(ctx, |ui| {
            if let Some(manifest) = &self.available {
                ui.heading(format!("Scripter {} er klar", manifest.version));
                ui.label("Nyt i denne version");
                egui::ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                    ui.label(if manifest.notes.trim().is_empty() { "Der følger ingen versionsnoter med." } else { &manifest.notes });
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(self.receiver.is_none(), egui::Button::new("Opdater")).clicked() {
                        self.accepted = true;
                        ctx.request_repaint();
                    }
                    if self.receiver.is_none() && ui.button("Behold versionen · opdater senere").clicked() {
                        later = true;
                    }
                });
            }
            if !self.message.is_empty() {
                ui.label(&self.message);
            }
        });
        if later {
            *open = false;
        }
    }

    pub(super) fn install_on_exit(&mut self) {
        let Some(ready) = self.ready.take() else { return };
        let Ready { work, manifest } = ready;
        // Transfer the private staging directory to the installer only if spawning it succeeds.
        match Command::new("/bin/bash")
            .args(["-c", INSTALLER, "scripter-install-update"])
            .arg(std::process::id().to_string())
            .arg(&self.bundle)
            .arg(work.path())
            .arg(manifest.version)
            .arg(manifest.sha256.to_ascii_lowercase())
            .env_remove("BASH_ENV")
            .env_remove("ENV")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(_) => {
                let _ = work.keep();
            }
            Err(error) => log::warn!("Klargjort Scripter-opdatering kunne ikke startes: {error}"),
        }
    }
}

fn check(key: &[u8; 32]) -> Result<Option<Manifest>, String> {
    if !FEED.starts_with("https://") {
        return Err("Opdateringskanalen skal bruge HTTPS.".into());
    }
    let http = Http::new("Scripter-Mac-Update")?;
    let Some(json) = http.get_bytes(&format!("{FEED}/mac-update.json"), 32 * 1024)? else { return Ok(None) };
    let signature = http.get_bytes(&format!("{FEED}/mac-update.sig"), 64)?.ok_or("Udgivelsens signatur mangler.")?;
    verify_manifest(key, &json, &signature, env!("CARGO_PKG_VERSION"))
}

fn download(manifest: Manifest) -> Result<Ready, String> {
    let http = Http::new("Scripter-Mac-Update")?;
    let work = tempfile::Builder::new()
        .prefix("scripter-mac-update-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .map_err(|e| e.to_string())?;
    let url = format!("{FEED}/scripter-{}-macos-universal.zip", manifest.version);
    http.download(&url, &archive(work.path()), manifest.size, &manifest.sha256.to_ascii_lowercase(), &Stop::default(), &mut |_| {})?;
    Ok(Ready { work, manifest })
}

fn archive(work: &Path) -> PathBuf {
    work.join("update.zip")
}
