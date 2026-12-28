//! `westmarch module ...`: local operator commands for module packages.
//!
//! NOTE: Discord offers installing only as an order to the AI, with a checksum
//! from the administrator (`discord/ai.rs`).
use crate::{
    cli::ModuleCommand,
    download::{fetch, is_https_host},
};
use anyhow::{anyhow, bail, Result};
use reqwest::Url;
use std::{io::Read, path::Path};
use westmarch_core::{
    config::Language,
    modules::{Installed, ModuleState, ModuleStore, MAX_PACKAGE_BYTES},
};

/// The only hosts packages may be downloaded from: GitHub and the servers it
/// uses for repository and release files. Other packages can be installed from
/// a local file.
const DOWNLOAD_HOSTS: [&str; 4] = [
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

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
            for module in store.list()?.iter().filter(|m| m.package.id == id) {
                permissions(module);
            }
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
    permissions(module);
}

/// What the module will be allowed to do once it is enabled.
fn permissions(module: &Installed) {
    for permission in &module.package.permissions {
        let texts = [Language::En, Language::De].map(|lang| permission.text(lang));
        println!("  Permission / Berechtigung: {}", texts.join(" / "));
    }
}

fn updated(module: &Installed) {
    let package = &module.package;
    println!(
        "Updated disabled / Deaktiviert aktualisiert: {} {}",
        package.id, package.version
    );
    permissions(module);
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

fn is_github(url: &Url) -> bool {
    is_https_host(url, &DOWNLOAD_HOSTS)
}

pub async fn download(url: &str) -> Result<Vec<u8>> {
    let url = Url::parse(url).map_err(|_| anyhow!("Invalid URL"))?;
    if !is_github(&url) {
        bail!("Modules can only be downloaded from GitHub over HTTPS; install others from a local file. / Module lassen sich nur per HTTPS von GitHub laden; andere bitte als lokale Datei installieren.");
    }
    fetch(url, is_github, MAX_PACKAGE_BYTES).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_github_is_a_download_source() {
        let accepted = |url| is_github(&Url::parse(url).unwrap());
        for url in [
            "https://github.com/owner/repo/releases/download/v1/m.toml",
            "https://raw.githubusercontent.com/owner/repo/main/m.toml",
        ] {
            assert!(accepted(url), "{url}");
        }
        for url in [
            "http://github.com/m.toml",
            "https://github.com:8443/m.toml",
            "https://user@github.com/m.toml",
            "https://github.com.attacker.example/m.toml",
            "https://attacker.example/github.com/m.toml",
            "https://attacker.github.io/m.toml",
            "https://127.0.0.1/m.toml",
        ] {
            assert!(!accepted(url), "{url}");
        }
    }
}
