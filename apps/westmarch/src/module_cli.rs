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

/// The only hosts packages may be downloaded from: GitHub and the servers it
/// uses for repository and release files. Other packages can be installed from
/// a local file.
///
/// NOTE: Compare complete host names. A check for a name ending would also
/// accept `github.com.attacker.example` or user pages.
const DOWNLOAD_HOSTS: [&str; 4] = [
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// GitHub release files need one redirect; leave a little room for changes.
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

fn is_https(url: &Url) -> bool {
    url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
}

fn is_github(url: &Url) -> bool {
    is_https(url)
        && url.port().is_none()
        && url
            .host_str()
            .is_some_and(|host| DOWNLOAD_HOSTS.contains(&host))
}

async fn download(url: &str) -> Result<Vec<u8>> {
    let url = Url::parse(url).map_err(|_| anyhow!("Invalid URL"))?;
    if !is_github(&url) {
        bail!("Modules can only be downloaded from GitHub over HTTPS; install others from a local file. / Module lassen sich nur per HTTPS von GitHub laden; andere bitte als lokale Datei installieren.");
    }
    fetch(url, extra_certificates()?, is_github).await
}

/// Download at most one package. `allowed` is checked again for each redirect.
async fn fetch(
    url: Url,
    trusted: Vec<reqwest::Certificate>,
    allowed: fn(&Url) -> bool,
) -> Result<Vec<u8>> {
    let redirects = Policy::custom(move |attempt| {
        if attempt.previous().len() > MAX_REDIRECTS || !allowed(attempt.url()) {
            attempt.error("Redirect refused")
        } else {
            attempt.follow()
        }
    });
    let mut client = reqwest::Client::builder()
        .https_only(true)
        .redirect(redirects)
        .timeout(Duration::from_secs(30));
    for certificate in trusted {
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{response::Redirect, routing::get, Router};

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

    /// Redirects are followed only while each target is allowed.
    #[tokio::test]
    async fn redirects_are_checked_and_limited() {
        fn allowed(url: &Url) -> bool {
            is_https(url) && url.path() != "/forbidden"
        }
        crate::install_crypto_provider();
        let to = |target: &'static str| get(move || async move { Redirect::temporary(target) });
        let app = Router::new()
            .route("/module", get(|| async { "content" }))
            .route("/forbidden", get(|| async { "content" }))
            .route("/huge", get(|| async { vec![b'x'; MAX_PACKAGE_BYTES + 1] }))
            .route("/release", to("/module"))
            .route("/leave", to("/forbidden"))
            .route("/insecure", to("http://127.0.0.1:1/module"))
            .route("/loop", to("/loop"));

        let tls = rcgen::generate_simple_self_signed(["127.0.0.1".to_owned()]).unwrap();
        let pem = tls.cert.pem();
        let config = axum_server::tls_rustls::RustlsConfig::from_pem(
            pem.clone().into(),
            tls.signing_key.serialize_pem().into(),
        )
        .await
        .unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("https://{}", listener.local_addr().unwrap());
        let server = axum_server::from_tcp_rustls(listener, config).unwrap();
        tokio::spawn(server.serve(app.into_make_service()));

        let get = async |path: &str| {
            let url = Url::parse(&format!("{base}{path}")).unwrap();
            let trusted = reqwest::Certificate::from_pem(pem.as_bytes()).unwrap();
            fetch(url, vec![trusted], allowed).await
        };
        assert_eq!(get("/module").await.unwrap(), b"content");
        assert_eq!(get("/release").await.unwrap(), b"content");
        for path in ["/leave", "/insecure", "/loop", "/huge", "/missing"] {
            assert!(get(path).await.is_err(), "{path}");
        }
    }
}
