//! Signed metadata for a Scripter Mac release.

use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::Deserialize;

const MAX_ARCHIVE: u64 = 256 * 1024 * 1024;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    app: String,
    pub(super) version: String,
    pub(super) size: u64,
    pub(super) sha256: String,
    #[serde(default)]
    pub(super) notes: String,
}

pub(super) fn public_key(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut key = [0; 32];
    for (byte, offset) in key.iter_mut().zip((0..hex.len()).step_by(2)) {
        *byte = u8::from_str_radix(hex.get(offset..offset + 2)?, 16).ok()?;
    }
    Some(key)
}

pub(super) fn verify_manifest(key: &[u8; 32], json: &[u8], signature: &[u8], current: &str) -> Result<Option<Manifest>, String> {
    UnparsedPublicKey::new(&ED25519, key).verify(json, signature).map_err(|_| "Udgivelsens signatur er ugyldig.")?;
    let manifest: Manifest = serde_json::from_slice(json).map_err(|_| "Udgivelsesfilen har et ugyldigt format.")?;
    let version = Version::parse(&manifest.version).ok().ok_or("Ugyldig version i udgivelsen.")?;
    let current = Version::parse(current).ok().ok_or("Det installerede versionsnummer er ugyldigt.")?;
    // The signed version is also part of a URL and filename. Accept stable numeric versions only.
    if manifest.app != "dk.haumannstudios.scripter"
        || manifest.version != version.to_string()
        || manifest.version.split('.').count() != 3
        || !manifest.version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || !(1..=MAX_ARCHIVE).contains(&manifest.size)
        || public_key(&manifest.sha256).is_none()
        || manifest.notes.len() > 4000
    {
        return Err("Udgivelsen har ugyldige pakkeoplysninger.".into());
    }
    Ok((version > current).then_some(manifest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    #[test]
    fn signed_manifest_binds_product_version_and_archive() {
        let signer = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let key: [u8; 32] = signer.public_key().as_ref().try_into().unwrap();
        assert_eq!(public_key(&key.iter().map(|byte| format!("{byte:02x}")).collect::<String>()), Some(key));
        let json = br#"{"app":"dk.haumannstudios.scripter","version":"0.18.0","size":1000,"sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","notes":"PDF-import og bedre manuskriptformatering."}"#;
        let sig = signer.sign(json);
        let accepted = verify_manifest(&key, json, sig.as_ref(), "0.17.2").unwrap().unwrap();
        assert_eq!((accepted.version.as_str(), accepted.size, accepted.sha256.len()), ("0.18.0", 1000, 64));
        assert_eq!(accepted.notes, "PDF-import og bedre manuskriptformatering.");
        assert!(verify_manifest(&key, json, sig.as_ref(), "0.18.0").unwrap().is_none());
        assert!(verify_manifest(&key, json, sig.as_ref(), "0.19.0").unwrap().is_none());
        let mut tampered = json.to_vec();
        tampered.push(b' ');
        assert!(verify_manifest(&key, &tampered, sig.as_ref(), "0.17.2").is_err());
        let changed_notes = std::str::from_utf8(json).unwrap().replace("PDF-import", "Andet indhold");
        assert!(verify_manifest(&key, changed_notes.as_bytes(), sig.as_ref(), "0.17.2").is_err());
        assert!(verify_manifest(&[0; 32], json, sig.as_ref(), "0.17.2").is_err());
        let other_product = std::str::from_utf8(json).unwrap().replace("dk.haumannstudios.scripter", "other");
        let other_sig = signer.sign(other_product.as_bytes());
        assert!(verify_manifest(&key, other_product.as_bytes(), other_sig.as_ref(), "0.17.2").is_err());
    }
}
