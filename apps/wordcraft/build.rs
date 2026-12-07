//! Windows only: embed the app icon and version info (VERSIONINFO) into `wordcraft.exe`, so it
//! shows in Explorer, the taskbar, the Start menu and Alt-Tab.
//!
//! Also prepare the optional Danish dictionary from the external Language data directory.
//! A missing resource compiler is a warning, so a
//! cross-compile from macOS or Linux still links, unless `WORDCRAFT_REQUIRE_WINRES=1` turns it
//! into an error (for release builds).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if let Err(e) = danish_dictionary() {
        eprintln!("building the Scripter Danish dictionary: {e}");
        std::process::exit(1);
    }
    println!("cargo:rerun-if-changed=../../assets/app-icon/scripter.ico");
    println!("cargo:rerun-if-env-changed=WORDCRAFT_REQUIRE_WINRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/app-icon/scripter.ico")
        .set("ProductName", "Scripter")
        .set("FileDescription", "Scripter screenplay editor")
        .set("CompanyName", "HAUMANN STUDIOS")
        .set("LegalCopyright", "Scripter modifications: Copyright (c) 2026 HAUMANN STUDIOS. See NOTICE for additional copyrights and licences.")
        .set("OriginalFilename", "Scripter.exe")
        .set("InternalName", "scripter");
    if let Err(e) = res.compile() {
        if std::env::var_os("WORDCRAFT_REQUIRE_WINRES").is_some() {
            eprintln!("embedding Windows resources failed: {e}");
            std::process::exit(1);
        }
        println!("cargo:warning=wordcraft.exe built without icon/version resources: {e}");
    }
}

fn danish_dictionary() -> std::io::Result<()> {
    use std::{collections::BTreeSet, io, path::PathBuf};

    println!("cargo:rerun-if-env-changed=CRAFT_I18N_DIR");
    let target = PathBuf::from(std::env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("OUT_DIR is unset"))?).join("scripter-da.dic");
    let Some(dir) = std::env::var_os("CRAFT_I18N_DIR") else {
        return std::fs::write(target, []);
    };
    let source = PathBuf::from(dir).join("language-data/da/cor1.5.1.0.tsv");
    println!("cargo:rerun-if-changed={}", source.display());
    let text = match std::fs::read_to_string(source) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return std::fs::write(target, []),
        Err(e) => return Err(e),
    };
    let forms: BTreeSet<&str> = text
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').skip(4);
            let form = fields.next()?;
            // COR 1.5.1.0 marks official forms N and accepted generated forms such as genitives K.
            if !matches!(fields.next(), Some("N" | "K")) {
                return None;
            }
            let edge = |c: char| c.is_alphanumeric();
            (form.starts_with(edge)
                && form.ends_with(edge)
                && form.chars().any(char::is_alphabetic)
                && form.chars().all(|c| edge(c) || matches!(c, '-' | '\'' | '’')))
            .then_some(form)
        })
        .collect();
    if forms.len() < 50_000 {
        return Err(io::Error::other("COR data is incomplete or has an unexpected format"));
    }
    let mut dictionary = format!("{}\n", forms.len());
    for form in forms {
        dictionary.push_str(form);
        dictionary.push('\n');
    }
    std::fs::write(target, dictionary)
}
