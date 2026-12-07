//! Mac updates authenticated by the studio key built into Scripter.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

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
    receiver: Option<Receiver<Result<Option<Ready>, String>>>,
    ready: Option<Ready>,
    message: String,
}

struct Ready {
    work: tempfile::TempDir,
    manifest: Manifest,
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
        Some(Self { bundle: bundle.to_path_buf(), key, receiver: None, ready: None, message: String::new() })
    }

    pub(super) fn tick(&mut self, ctx: &egui::Context, startup: bool, manual: bool) {
        if (startup || manual) && self.receiver.is_none() && self.ready.is_none() {
            let (send, receive) = mpsc::sync_channel(1);
            let key = self.key;
            let repaint = ctx.clone();
            match std::thread::Builder::new().name("scripter-mac-update".into()).spawn(move || {
                let _ = send.send(download(&key));
                repaint.request_repaint();
            }) {
                Ok(_) => {
                    self.receiver = Some(receive);
                    self.message = "Søger efter opdateringer…".into();
                }
                Err(error) => self.message = format!("Opdateringstjekket kunne ikke starte. {error}"),
            }
        }
        let Some(receiver) = &self.receiver else { return };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err("Opdateringstjekket stoppede.".into()),
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_secs(1));
                return;
            }
        };
        self.receiver = None;
        self.message = match result {
            Ok(None) => "Der er ingen nyere Mac-udgave tilgængelig.".into(),
            Ok(Some(ready)) => {
                let message = format!("Scripter {} er hentet og installeres, når du afslutter appen.", ready.manifest.version);
                self.ready = Some(ready);
                message
            }
            Err(error) => format!("Scripter kunne ikke hente en opdatering. {error}"),
        };
    }

    pub(super) fn show(&self, ctx: &egui::Context, open: &mut bool) {
        egui::Window::new("Søg efter opdateringer").open(open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.label(&self.message);
        });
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

fn download(key: &[u8; 32]) -> Result<Option<Ready>, String> {
    if !FEED.starts_with("https://") {
        return Err("Opdateringskanalen skal bruge HTTPS.".into());
    }
    let http = Http::new("Scripter-Mac-Update")?;
    let Some(json) = http.get_bytes(&format!("{FEED}/mac-update.json"), 4096)? else { return Ok(None) };
    let signature = http.get_bytes(&format!("{FEED}/mac-update.sig"), 64)?.ok_or("Udgivelsens signatur mangler.")?;
    let Some(manifest) = verify_manifest(key, &json, &signature, env!("CARGO_PKG_VERSION"))? else { return Ok(None) };
    let work = tempfile::Builder::new()
        .prefix("scripter-mac-update-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .map_err(|e| e.to_string())?;
    let url = format!("{FEED}/scripter-{}-macos-universal.zip", manifest.version);
    http.download(&url, &archive(work.path()), manifest.size, &manifest.sha256.to_ascii_lowercase(), &Stop::default(), &mut |_| {})?;
    Ok(Some(Ready { work, manifest }))
}

fn archive(work: &Path) -> PathBuf {
    work.join("update.zip")
}
