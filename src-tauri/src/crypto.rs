//! AES-256-GCM encryption with a key held in the OS credential store.
//!
//! The key never lives on disk. On Windows it is stored in Credential Manager,
//! on Linux in the Secret Service, on macOS in the Keychain - all via `keyring`.
//! Ciphertext layout is `nonce (12 bytes) || ciphertext || tag (16 bytes)`.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};

pub const SERVICE: &str = "com.karanrastogi.displaypet";
pub const ACCOUNT: &str = "vector-memory-key";
pub const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;

/// Generates a fresh 32-byte AES-256 key.
pub fn generate_key() -> [u8; KEY_LEN] {
    let mut key = [0u8; KEY_LEN];
    getrandom::fill(&mut key).expect("os random source available");
    key
}

/// Loads the key from the OS credential store, creating and persisting one on
/// first run.
pub fn load_or_create_key() -> Result<[u8; KEY_LEN], String> {
    let entry = keyring::Entry::new(SERVICE, ACCOUNT).map_err(|e| format!("keychain entry: {e}"))?;

    match entry.get_secret() {
        Ok(secret) => {
            let key: [u8; KEY_LEN] = secret
                .as_slice()
                .try_into()
                .map_err(|_| "stored key has unexpected length".to_string())?;
            Ok(key)
        }
        Err(keyring::Error::NoEntry) => {
            let key = generate_key();
            entry
                .set_secret(&key)
                .map_err(|e| format!("unable to store key in keychain: {e}"))?;
            Ok(key)
        }
        Err(err) => Err(format!("unable to read key from keychain: {err}")),
    }
}

/// Encrypts plaintext with AES-256-GCM under a random nonce.
pub fn encrypt(key: &[u8; KEY_LEN], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!("cipher init: {e}"))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce_bytes).map_err(|e| format!("nonce: {e}"))?;
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|e| format!("encrypt: {e}"))?;

    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypts a blob produced by [`encrypt`]. Fails if the tag or nonce is wrong.
pub fn decrypt(key: &[u8; KEY_LEN], blob: &[u8]) -> Result<Vec<u8>, String> {
    if blob.len() < NONCE_LEN {
        return Err("ciphertext too short".into());
    }
    let (nonce_bytes, ciphertext) = blob.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!("cipher init: {e}"))?;
    let nonce = Nonce::from_slice(nonce_bytes);
    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|e| format!("decrypt: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_plaintext() {
        let key = generate_key();
        let blob = encrypt(&key, b"secret productivity text").unwrap();
        assert_ne!(&blob[NONCE_LEN..], b"secret productivity text");
        assert_eq!(decrypt(&key, &blob).unwrap(), b"secret productivity text");
    }

    #[test]
    fn nonce_is_unique_per_message() {
        let key = generate_key();
        let a = encrypt(&key, b"same").unwrap();
        let b = encrypt(&key, b"same").unwrap();
        assert_ne!(a, b, "identical plaintext must not produce identical blobs");
    }

    #[test]
    fn tampering_is_rejected() {
        let key = generate_key();
        let mut blob = encrypt(&key, b"tamper me").unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 0x01;
        assert!(decrypt(&key, &blob).is_err());
    }

    #[test]
    fn wrong_key_fails() {
        let blob = encrypt(&generate_key(), b"data").unwrap();
        assert!(decrypt(&generate_key(), &blob).is_err());
    }

    #[test]
    fn rejects_truncated_blob() {
        assert!(decrypt(&generate_key(), &[0u8; 4]).is_err());
    }
}
