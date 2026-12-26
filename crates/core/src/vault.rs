//! Passphrase-protected Discord credential envelope. No key is saved beside it.
use crate::config::read_text_limit;
use anyhow::{anyhow, bail, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::path::Path;
use zeroize::Zeroizing;

/// NOTE: The project owner chose this low limit on purpose, for ease of use.
/// `setup.html` repeats the number; a test in `setup_web.rs` compares them.
pub const MIN_PASSPHRASE_CHARS: usize = 6;
const MAX_SECRET_BYTES: usize = 4096;
const SALT_BYTES: usize = 16;
const NONCE_BYTES: usize = 24;
/// Authentication tag that XChaCha20-Poly1305 appends to the ciphertext.
const TAG_BYTES: usize = 16;

/// Persisted form of the encrypted token; all binary fields are hex encoded.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vault {
    version: u32,
    salt: String,
    nonce: String,
    ciphertext: String,
}

/// Decoded and size-checked vault fields.
struct Parts {
    salt: Vec<u8>,
    nonce: Vec<u8>,
    ciphertext: Vec<u8>,
}

/// Derive the encryption key from the passphrase.
///
/// NOTE: These Argon2id costs (19 MiB, 2 passes) are part of vault version 1.
/// Changing them makes existing vaults unreadable; add a new version instead.
fn derive(password: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let mut key = Zeroizing::new([0u8; 32]);
    let params =
        Params::new(19_456, 2, 1, Some(32)).map_err(|_| anyhow!("Invalid KDF parameters"))?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|_| anyhow!("Key derivation failed"))?;
    Ok(key)
}

impl Vault {
    pub fn encrypt(secret: &str, password: &str) -> Result<Self> {
        if secret.is_empty() || secret.len() > MAX_SECRET_BYTES {
            bail!("Invalid secret length");
        }
        if password.chars().count() < MIN_PASSPHRASE_CHARS {
            bail!("Vault passphrase must have at least {MIN_PASSPHRASE_CHARS} characters");
        }
        let mut salt = [0; SALT_BYTES];
        let mut nonce = [0; NONCE_BYTES];
        OsRng
            .try_fill_bytes(&mut salt)
            .map_err(|_| anyhow!("Secure random source failed"))?;
        OsRng
            .try_fill_bytes(&mut nonce)
            .map_err(|_| anyhow!("Secure random source failed"))?;
        let key = derive(password, &salt)?;
        let cipher =
            XChaCha20Poly1305::new_from_slice(key.as_ref()).map_err(|_| anyhow!("Invalid key"))?;
        let ciphertext = cipher
            .encrypt(XNonce::from_slice(&nonce), secret.as_bytes())
            .map_err(|_| anyhow!("Encryption failed"))?;
        Ok(Self {
            version: 1,
            salt: hex::encode(salt),
            nonce: hex::encode(nonce),
            ciphertext: hex::encode(ciphertext),
        })
    }

    /// Read a vault and check its structure. This does not need the passphrase.
    pub fn load(path: &Path) -> Result<Self> {
        let vault: Self = toml::from_str(&read_text_limit(path, 16_384)?)
            .map_err(|_| anyhow!("Invalid credential vault"))?;
        vault.parts()?;
        Ok(vault)
    }

    fn parts(&self) -> Result<Parts> {
        if self.version != 1 {
            bail!("Unsupported vault version");
        }
        let decode = |field: &str| hex::decode(field).map_err(|_| anyhow!("Invalid vault"));
        let parts = Parts {
            salt: decode(&self.salt)?,
            nonce: decode(&self.nonce)?,
            ciphertext: decode(&self.ciphertext)?,
        };
        let ciphertext_sizes = TAG_BYTES + 1..=TAG_BYTES + MAX_SECRET_BYTES;
        if parts.salt.len() != SALT_BYTES
            || parts.nonce.len() != NONCE_BYTES
            || !ciphertext_sizes.contains(&parts.ciphertext.len())
        {
            bail!("Invalid vault");
        }
        Ok(parts)
    }

    pub fn decrypt(&self, password: &str) -> Result<Zeroizing<String>> {
        let Parts {
            salt,
            nonce,
            ciphertext,
        } = self.parts()?;
        let key = derive(password, &salt)?;
        let cipher =
            XChaCha20Poly1305::new_from_slice(key.as_ref()).map_err(|_| anyhow!("Invalid key"))?;
        let plaintext = Zeroizing::new(
            cipher
                .decrypt(XNonce::from_slice(&nonce), ciphertext.as_ref())
                .map_err(|_| anyhow!("Cannot unlock vault (wrong passphrase or damaged data)"))?,
        );
        Ok(Zeroizing::new(String::from_utf8(plaintext.to_vec())?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vault_roundtrip_and_wrong_password() {
        let v = Vault::encrypt("test-secret", "test passphrase 123").unwrap();
        assert_eq!(
            v.decrypt("test passphrase 123").unwrap().as_str(),
            "test-secret"
        );
        assert!(v.decrypt("incorrect passphrase").is_err());
        assert!(!toml::to_string(&v).unwrap().contains("test-secret"));
    }
}
