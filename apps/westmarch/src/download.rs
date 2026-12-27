//! The only place that fetches files from the internet.
//!
//! NOTE: Every caller passes its own list of allowed addresses. It is checked
//! again for each redirect. Keep docs/*/architecture.md in step with changes.
use anyhow::{anyhow, bail, Result};
use reqwest::{redirect::Policy, StatusCode, Url};
use std::{path::Path, time::Duration};
use westmarch_core::config::read_text_limit;

/// GitHub release files need one redirect; leave a little room for changes.
const MAX_REDIRECTS: usize = 5;
/// Models on an own computer are slow. Discord accepts an answer for 15 minutes.
const PROVIDER_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// For a new version over a slow connection.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const MAX_PROVIDER_BYTES: usize = 1024 * 1024;

/// HTTPS on the standard port of exactly this host, without credentials.
pub fn is_https_host(url: &Url, hosts: &[&str]) -> bool {
    // NOTE: Compare complete host names. A check for a name ending would also
    // accept `github.com.attacker.example` or user pages.
    is_https(url) && url.port().is_none() && url.host_str().is_some_and(|h| hosts.contains(&h))
}

fn is_https(url: &Url) -> bool {
    url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
}

/// Download at most `max_bytes`.
pub async fn fetch(url: Url, allowed: fn(&Url) -> bool, max_bytes: usize) -> Result<Vec<u8>> {
    if !allowed(&url) {
        bail!("Address not allowed");
    }
    fetch_trusting(url, extra_certificates()?, allowed, max_bytes).await
}

/// Ask a server and return the status with the answer, also for errors like 404.
/// With a `body` it is sent as JSON (POST).
///
/// NOTE: Without encryption only on this computer, for a database that runs next
/// to the bot. `parse_website` in the core has the same rule.
pub async fn request(
    url: Url,
    allowed: impl Fn(&Url) -> bool + Send + Sync + 'static,
    body: Option<&serde_json::Value>,
    key: Option<&str>,
    max_bytes: usize,
) -> Result<(u16, Vec<u8>)> {
    let is_local =
        url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1"));
    if !allowed(&url) || !(is_https(&url) || is_local) {
        bail!("Address not allowed");
    }
    let client = builder(extra_certificates()?, allowed)
        .https_only(!is_local)
        .timeout(Duration::from_secs(10))
        .build()?;
    let mut request = match body {
        Some(body) => client
            .post(url)
            .header("content-type", "application/json")
            .body(body.to_string()),
        None => client.get(url),
    };
    if let Some(key) = key {
        request = request.bearer_auth(key);
    }
    let response = request.send().await?;
    let status = response.status().as_u16();
    Ok((status, read(response, max_bytes).await?))
}

/// Ask the provider of the AI. The operator has entered the address.
///
/// NOTE: Without redirects, so that the key never reaches another server.
pub async fn ask_provider(
    url: Url,
    headers: &[(&'static str, String)],
    body: &serde_json::Value,
) -> Result<(StatusCode, Vec<u8>)> {
    let allowed = url.clone();
    let mut request = builder(extra_certificates()?, move |url| *url == allowed)
        .redirect(Policy::none())
        .https_only(url.scheme() == "https")
        .timeout(PROVIDER_TIMEOUT)
        .build()?
        .post(url)
        .header("content-type", "application/json")
        .body(body.to_string());
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let response = request.send().await?;
    let status = response.status();
    Ok((status, read(response, MAX_PROVIDER_BYTES).await?))
}

/// A client that follows redirects only to allowed addresses.
fn builder(
    trusted: Vec<reqwest::Certificate>,
    allowed: impl Fn(&Url) -> bool + Send + Sync + 'static,
) -> reqwest::ClientBuilder {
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
    client
}

async fn fetch_trusting(
    url: Url,
    trusted: Vec<reqwest::Certificate>,
    allowed: fn(&Url) -> bool,
    max_bytes: usize,
) -> Result<Vec<u8>> {
    let response = builder(trusted, allowed)
        // GitHub refuses requests without a name.
        .user_agent("westmarch")
        // A slow connection may take its time, but not stop completely.
        .read_timeout(Duration::from_secs(30))
        .timeout(DOWNLOAD_TIMEOUT)
        .build()?
        .get(url)
        .send()
        .await
        .map_err(|_| anyhow!("Download failed (network, certificate or redirect)"))?;
    if !response.status().is_success() {
        bail!("Download returned HTTP {}", response.status());
    }
    read(response, max_bytes).await
}

async fn read(mut response: reqwest::Response, max_bytes: usize) -> Result<Vec<u8>> {
    // Count the received bytes; a server may lie about the content length.
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow!("Download interrupted"))?
    {
        if bytes.len() + chunk.len() > max_bytes {
            bail!("Download too large");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// For talking to the authority that issues the certificate of the website.
/// It answers without redirects.
pub fn authority_client() -> Result<reqwest::Client> {
    let mut client = reqwest::Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(30));
    for certificate in extra_certificates()? {
        client = client.add_root_certificate(certificate);
    }
    Ok(client.build()?)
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

    const LIMIT: usize = 1000;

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
            .route("/huge", get(|| async { vec![b'x'; LIMIT + 1] }))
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
            fetch_trusting(url, vec![trusted], allowed, LIMIT).await
        };
        assert_eq!(get("/module").await.unwrap(), b"content");
        assert_eq!(get("/release").await.unwrap(), b"content");
        for path in ["/leave", "/insecure", "/loop", "/huge", "/missing"] {
            assert!(get(path).await.is_err(), "{path}");
        }
    }
}
