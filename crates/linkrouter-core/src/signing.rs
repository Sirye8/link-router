//! Checking signatures on catalog updates and release files. Only files signed
//! with the project's key are accepted; the private key is never in the
//! repository (see tools/sign).

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, VerifyingKey};

/// The project's public signing key.
pub const PUBLIC_KEY: &str = "PvZubwRy+zO4zPsb4BJ0Z7qOSi/WDcL8ui8/2itnMoE=";

/// Checks `sig_text` (one line of base64, as written by `linkrouter-sign`) against `data`.
pub fn verify(data: &[u8], sig_text: &str) -> Result<(), String> {
    verify_with(PUBLIC_KEY, data, sig_text)
}

fn verify_with(key: &str, data: &[u8], sig_text: &str) -> Result<(), String> {
    let key: [u8; 32] = STANDARD.decode(key).ok().and_then(|k| k.try_into().ok()).ok_or("bad public key")?;
    let key = VerifyingKey::from_bytes(&key).map_err(|_| "bad public key")?;
    let sig: [u8; 64] = STANDARD.decode(sig_text.trim()).ok().and_then(|s| s.try_into().ok()).ok_or("the signature file is damaged")?;
    key.verify_strict(data, &Signature::from_bytes(&sig)).map_err(|_| "the signature does not match".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn accepts_only_matching_signatures() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let public = STANDARD.encode(key.verifying_key().to_bytes());
        let sig = STANDARD.encode(key.sign(b"catalog").to_bytes());
        assert!(verify_with(&public, b"catalog", &sig).is_ok());
        assert!(verify_with(&public, b"catalog!", &sig).is_err());
        assert!(verify_with(&public, b"catalog", "not base64").is_err());
        // Signed by another key.
        assert!(verify(b"catalog", &sig).is_err());
    }

    #[test]
    fn the_public_key_is_valid() {
        let key: [u8; 32] = STANDARD.decode(PUBLIC_KEY).unwrap().try_into().unwrap();
        assert!(VerifyingKey::from_bytes(&key).is_ok());
    }
}
