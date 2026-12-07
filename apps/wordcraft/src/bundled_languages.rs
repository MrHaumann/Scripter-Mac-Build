//! Register the dictionary carried in the desktop app using the existing Language pack reader.

use std::{io, path::Path};

const DANISH: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/scripter-da.dic"));
const DANISH_AFFIXES: &str = "SET UTF-8\nLANG da_DK\nTRY erntaisdlogkvmfubpæhøjåycxzqw\n";
const DANISH_PACK: &str = "locale = \"da\"\nname = \"Dansk\"\nlicence = \"CC0-1.0\"\nversion = \"1.5.1.0\"\n";
const DANISH_NOTICE: &str = "Dansk Sprognævn: COR₁ 1.5.1.0, https://ordregister.dk/.\n+    Normerede og sandsynligvis korrekte enkeltordsformer, uddraget af COR. CC0 1.0, https://creativecommons.org/publicdomain/zero/1.0/.\n";

pub(super) fn load() {
    if DANISH.is_empty() {
        return;
    }
    if let Some(dir) = wordcraft_proof::packs::packs_dir() {
        match install_danish(&dir, DANISH) {
            Ok(true) => wordcraft_proof::packs::reload(),
            Ok(false) => (),
            Err(error) => log::warn!("bundled Danish dictionary: {error}"),
        }
    }
}

fn install_danish(root: &Path, dictionary: &[u8]) -> io::Result<bool> {
    let target = root.join("da");
    if target.symlink_metadata().is_ok() {
        // A person may already have installed another Danish pack. Keep their dictionary.
        return Ok(false);
    }
    std::fs::create_dir_all(root)?;
    let staging = tempfile::Builder::new().prefix(".scripter-da-").tempdir_in(root)?;
    let pack = staging.path().join("da");
    std::fs::create_dir(&pack)?;
    std::fs::write(pack.join("spelling.aff"), DANISH_AFFIXES)?;
    std::fs::write(pack.join("spelling.dic"), dictionary)?;
    std::fs::write(pack.join("pack.toml"), DANISH_PACK)?;
    std::fs::create_dir(pack.join("LICENCES"))?;
    std::fs::write(pack.join("LICENCES/COR.txt"), DANISH_NOTICE)?;
    match std::fs::rename(pack, &target) {
        Ok(()) => Ok(true),
        Err(_) if target.symlink_metadata().is_ok() => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_danish_pack_is_recognized_and_keeps_an_existing_dictionary() {
        let root = tempfile::tempdir().unwrap();
        let words = if DANISH.is_empty() { "3\nkøkken\nmanuskript\nmanuskriptet\n".as_bytes() } else { DANISH };
        assert!(install_danish(root.path(), words).unwrap());
        assert!(!install_danish(root.path(), b"1\nwhatever\n").unwrap());
        wordcraft_proof::packs::set_packs_dir(Some(root.path().to_path_buf()));
        assert!(wordcraft_proof::has_dictionary(Some("da-DK")));
        let danish = wordcraft_proof::ProofLang::from_tag(Some("da-DK"));
        let english = wordcraft_proof::ProofLang::from_tag(Some("en-US"));
        if !DANISH.is_empty() {
            assert!(wordcraft_proof::packs::embedded_locales().contains(&"en-us"));
        }
        assert!(wordcraft_proof::check_spelling_in("køkken manuskriptet", danish).is_empty());
        assert_eq!(wordcraft_proof::check_spelling_in("manuskriptt", danish).len(), 1);
        assert!(wordcraft_proof::suggest_in("manuskriptt", 8, danish).contains(&"manuskript".to_string()));
        assert!(wordcraft_proof::check_spelling_in("screenplay", english).is_empty());
        assert_eq!(wordcraft_proof::check_spelling_in("screnplay", english).len(), 1);
        wordcraft_proof::packs::set_packs_dir(None);
    }

    #[test]
    fn new_screenplay_uses_the_preferred_proofing_language() {
        let mut session = wordcraft_engine::Session::new(wordcraft_engine::screenplay::blank_document());
        session.run("review.language.preferred", &serde_json::json!({"lang":"en-GB"})).unwrap();
        session.run("file.new", &serde_json::json!({"template":"screenplay"})).unwrap();
        assert_eq!(session.doc.styles.default_chr.lang.as_deref(), Some("en-GB"));
    }
}
