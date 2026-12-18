//! Passphrase-protected Discord credential envelope. No key is saved beside it.
use anyhow::{anyhow, bail, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vault {
    version: u32,
    salt: String,
    nonce: String,
    ciphertext: String,
}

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
        if secret.is_empty() || secret.len() > 4096 {
            bail!("Invalid secret length");
        }
        if password.chars().count() < 12 {
            bail!("Vault passphrase must have at least 12 characters");
        }
        let mut salt = [0; 16];
        let mut nonce = [0; 24];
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

    pub fn decrypt(&self, password: &str) -> Result<Zeroizing<String>> {
        if self.version != 1 {
            bail!("Unsupported vault version");
        }
        let salt = hex::decode(&self.salt).map_err(|_| anyhow!("Invalid vault"))?;
        let nonce = hex::decode(&self.nonce).map_err(|_| anyhow!("Invalid vault"))?;
        let ciphertext = hex::decode(&self.ciphertext).map_err(|_| anyhow!("Invalid vault"))?;
        if salt.len() != 16 || nonce.len() != 24 || ciphertext.len() > 4112 {
            bail!("Invalid vault");
        }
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
