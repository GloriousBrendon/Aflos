//! Official integrations' signatures (SPEC-integrations T6): the manifest
//! file, signed with Ed25519, the signature beside it as
//! `aflos-integration.toml.sig` (128 hex digits). Aflos checks it against
//! the key built into it; the private key stays offline with Aflos's
//! maintainer.

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};

/// The signature file's name, beside the manifest.
pub const FILE: &str = "aflos-integration.toml.sig";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim();
    if text.len() != N * 2 || !text.is_ascii() {
        return None;
    }
    let mut out = [0u8; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// Whether `signature` (the .sig file's text) is `key`'s over `manifest`
/// (the manifest file's exact text). `key` is the public key in hex.
pub fn verify(manifest: &str, signature: &str, key: &str) -> bool {
    let (Some(key), Some(sig)) = (unhex::<32>(key), unhex::<64>(signature)) else {
        return false;
    };
    let Ok(key) = VerifyingKey::from_bytes(&key) else {
        return false;
    };
    key.verify(manifest.as_bytes(), &Signature::from_bytes(&sig))
        .is_ok()
}

/// Signs `manifest` with `secret` (the private key in hex): the .sig
/// file's text.
pub fn sign(manifest: &str, secret: &str) -> Option<String> {
    let key = SigningKey::from_bytes(&unhex::<32>(secret)?);
    Some(hex(&key.sign(manifest.as_bytes()).to_bytes()))
}

/// The public key (hex) for a private one (hex).
pub fn public_of(secret: &str) -> Option<String> {
    let key = SigningKey::from_bytes(&unhex::<32>(secret)?);
    Some(hex(key.verifying_key().as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";

    #[test]
    fn a_signature_verifies_and_a_changed_manifest_doesnt() {
        let key = public_of(SECRET).unwrap();
        let manifest = "id = \"org.aflos.example\"\nversion = \"1.0.0\"\n";
        let sig = sign(manifest, SECRET).unwrap();
        assert_eq!(sig.len(), 128);
        assert!(verify(manifest, &sig, &key));
        assert!(
            !verify(&manifest.replace("1.0.0", "6.6.6"), &sig, &key),
            "tampered"
        );
        let other = public_of(&"11".repeat(32)).unwrap();
        assert!(!verify(manifest, &sig, &other), "someone else's key");
        assert!(!verify(manifest, "not hex", &key));
        assert!(!verify(manifest, &sig, "short"));
    }
}
