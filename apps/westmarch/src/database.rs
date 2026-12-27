//! Opens the community data: a local file, or a PostgreSQL server if the
//! operator has moved it there (`westmarch data to-postgres`).
//!
//! NOTE: Everything here waits for the disk or the network. Async code must
//! call it through `tokio::task::spawn_blocking`.
use anyhow::{anyhow, Context, Result};
use rustls::{
    pki_types::{pem::PemObject, CertificateDer},
    ClientConfig, RootCertStore,
};
use std::{path::Path, sync::Arc};
use westmarch_core::{
    config::{read_text_limit, Paths},
    store::{Address, Database},
};

/// `address` is the decrypted content of `database.toml`.
pub fn open(paths: &Paths, address: Option<&str>) -> Result<Database> {
    match address {
        Some(address) => Database::open_server(Address::new(address, tls()?)?),
        None => Database::open(&paths.database()),
    }
}

/// Only for reading, also while the bot is running.
pub fn view(address: &str) -> Result<Database> {
    Database::view_server(Address::new(address, tls()?)?)
}

/// The usual authorities, and those of `SSL_CERT_FILE`: many providers of
/// databases sign their certificates themselves.
fn tls() -> Result<ClientConfig> {
    let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Some(path) = std::env::var_os("SSL_CERT_FILE") {
        let pem = read_text_limit(Path::new(&path), 4 * 1024 * 1024)?;
        for certificate in CertificateDer::pem_slice_iter(pem.as_bytes()) {
            let certificate = certificate.map_err(|_| anyhow!("Invalid SSL_CERT_FILE"))?;
            // Lists of the system contain old entries that cannot be used.
            let _ = roots.add(certificate);
        }
    }
    let provider = rustls::crypto::CryptoProvider::get_default().context("No crypto provider")?;
    let config = ClientConfig::builder_with_provider(Arc::clone(provider))
        .with_safe_default_protocol_versions()?;
    Ok(config.with_root_certificates(roots).with_no_client_auth())
}
