//! A database of its own on the server that `scripts/postgres_test.sh` starts.
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc,
};
use westmarch_core::store::{Address, Database};

/// The server of the tests is on this computer and does not encrypt here.
#[allow(deprecated)] // See `install_crypto_provider` of the bot.
pub fn address(text: &str) -> Address {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
    Address::new(text, tls).unwrap()
}

/// Create a database and return its address. `server` ends with `/`.
pub fn create(server: &str) -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("test_{}_{number}", std::process::id());
    let mut client = postgres::Client::connect(&format!("{server}postgres"), postgres::NoTls);
    let create = format!("CREATE DATABASE {name}");
    client.as_mut().unwrap().batch_execute(&create).unwrap();
    format!("{server}{name}")
}

pub fn empty(server: &str) -> Database {
    Database::open_server(address(&create(server))).unwrap()
}
