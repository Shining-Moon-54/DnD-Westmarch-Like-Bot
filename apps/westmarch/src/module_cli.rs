//! `westmarch module ...`: local operator commands for module packages.
//!
//! NOTE: Installing and downloading are deliberately not available in Discord.
use crate::cli::ModuleCommand;
use anyhow::{anyhow, bail, Result};
use reqwest::{redirect::Policy, Url};
use std::{io::Read, path::Path, time::Duration};
use westmarch_core::{
    config::read_text_limit,
    modules::{Installed, ModuleState, ModuleStore, MAX_PACKAGE_BYTES},
};

/// GitHub release files need one redirect; leave some room for mirrors.
const MAX_REDIRECTS: usize = 5;

pub async fn run(store: &ModuleStore, command: ModuleCommand) -> Result<()> {
    match command {
        ModuleCommand::List => list(store)?,
        ModuleCommand::Install { file, sha256 } => {
            installed(&store.install(&read_package(&file)?, &sha256)?);
        }
        ModuleCommand::Download { url, sha256 } => {
            installed(&store.install(&download(&url).await?, &sha256)?);
        }
        ModuleCommand::Update { id, file, sha256 } => {
            updated(&store.update(&id, &read_package(&file)?, &sha256)?);
        }
        ModuleCommand::UpdateDownload { id, url, sha256 } => {
            updated(&store.update(&id, &download(&url).await?, &sha256)?);
        }
        ModuleCommand::Remove { id } => {
            store.remove(&id)?;
            println!("Removed / Entfernt: {id}");
        }
        ModuleCommand::Enable { id } => {
            store.set_enabled(&id, true)?;
            println!("Enabled / Aktiviert: {id}");
        }
        ModuleCommand::Disable { id } => {
            store.set_enabled(&id, false)?;
            println!("Disabled / Deaktiviert: {id}");
        }
    }
    Ok(())
}

fn installed(module: &Installed) {
    let id = &module.package.id;
    println!("Installed disabled / Deaktiviert installiert: {id}");
}

fn updated(module: &Installed) {
    let package = &module.package;
    println!(
        "Updated disabled / Deaktiviert aktualisiert: {} {}",
        package.id, package.version
    );
}

fn list(store: &ModuleStore) -> Result<()> {
    let modules = store.list()?;
    if modules.is_empty() {
        println!("No installed modules / Keine installierten Module");
    }
    for module in modules {
        let state = match module.state() {
            ModuleState::Enabled => "enabled",
            ModuleState::Disabled => "disabled",
            ModuleState::Incompatible => "incompatible",
        };
        println!("{} {} {state}", module.package.id, module.package.version);
    }
    Ok(())
}

/// Read at most one byte more than allowed; the core rejects larger packages.
fn read_package(file: &Path) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    std::fs::File::open(file)?
        .take(MAX_PACKAGE_BYTES as u64 + 1)
        .read_to_end(&mut raw)?;
    Ok(raw)
}

fn is_allowed(url: &Url) -> bool {
    url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
}

/// Download a package over HTTPS.
///
/// NOTE: Redirects may lead to another host. That is safe because every hop
/// must use HTTPS and the operator's SHA-256 value still has to match.
async fn download(url: &str) -> Result<Vec<u8>> {
    let url = Url::parse(url).map_err(|_| anyhow!("Invalid URL"))?;
    if !is_allowed(&url) {
        bail!("Use an HTTPS URL without embedded credentials");
    }
    let redirects = Policy::custom(|attempt| {
        if attempt.previous().len() > MAX_REDIRECTS || !is_allowed(attempt.url()) {
            attempt.error("Redirect refused")
        } else {
            attempt.follow()
        }
    });
    let mut client = reqwest::Client::builder()
        .https_only(true)
        .redirect(redirects)
        .timeout(Duration::from_secs(30));
    for certificate in extra_certificates()? {
        client = client.add_root_certificate(certificate);
    }

    let mut response = client
        .build()?
        .get(url)
        .send()
        .await
        .map_err(|_| anyhow!("Download failed (network, certificate or redirect)"))?;
    if !response.status().is_success() {
        bail!("Download returned HTTP {}", response.status());
    }
    // Count the received bytes; a server may lie about the content length.
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow!("Download interrupted"))?
    {
        if bytes.len() + chunk.len() > MAX_PACKAGE_BYTES {
            bail!("Module too large");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Additional trusted certificates for managed networks (`SSL_CERT_FILE`).
/// Certificate and host name checks always stay enabled.
fn extra_certificates() -> Result<Vec<reqwest::Certificate>> {
    let Some(path) = std::env::var_os("SSL_CERT_FILE") else {
        return Ok(Vec::new());
    };
    let pem = read_text_limit(Path::new(&path), 4 * 1024 * 1024)
        .map_err(|_| anyhow!("Cannot read configured SSL_CERT_FILE"))?;
    let certificates = reqwest::Certificate::from_pem_bundle(pem.as_bytes())
        .map_err(|_| anyhow!("Invalid CA certificate bundle in SSL_CERT_FILE"))?;
    if certificates.is_empty() {
        bail!("No CA certificates in SSL_CERT_FILE");
    }
    Ok(certificates)
}
