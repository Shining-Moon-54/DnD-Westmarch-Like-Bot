//! Temporary setup UI: independent of Discord and the future public portal.
use anyhow::{anyhow, bail, Result};
use axum::{
    extract::{DefaultBodyLimit, Form, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
    Router,
};
use axum_server::{tls_rustls::RustlsConfig, Handle};
use rand_core::{OsRng, RngCore};
use serde::Deserialize;
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tokio::sync::Mutex;
use westmarch_core::{
    config::{Language, Paths},
    ORIGINAL,
};
use zeroize::Zeroizing;

const LIFETIME: Duration = Duration::from_secs(15 * 60);
const MAX_ATTEMPTS: usize = 8;
const PAGE: &str = include_str!("setup.html");

#[derive(Clone)]
struct SetupState {
    paths: Paths,
    host: String,
    origin: String,
    code: Arc<Zeroizing<String>>,
    deadline: Instant,
    attempts: Arc<AtomicUsize>,
    lock: Arc<Mutex<()>>,
    handle: Handle<SocketAddr>,
}

#[derive(Deserialize)]
struct SetupForm {
    code: String,
    bot_token: String,
    guild_id: String,
    language: Language,
    passphrase: String,
    confirmation: String,
}

fn reply(status: StatusCode, html: String) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Html(html),
    ).into_response()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn info(status: StatusCode, message: &str) -> Response {
    reply(status, format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Westmarch setup</title><h1>Westmarch setup</h1><p>{}</p><p><a href=\"/\">Setup</a></p><p><a href=\"{}\">Original project</a></p></html>", escape(message), ORIGINAL))
}

fn host_ok(state: &SetupState, headers: &HeaderMap) -> bool {
    headers.get(header::HOST).and_then(|v| v.to_str().ok()) == Some(state.host.as_str())
}

async fn page(State(state): State<SetupState>, headers: HeaderMap) -> Response {
    if !host_ok(&state, &headers) {
        return info(StatusCode::FORBIDDEN, "Invalid host");
    }
    if Instant::now() >= state.deadline {
        return info(StatusCode::GONE, "Setup expired. Restart locally.");
    }
    reply(StatusCode::OK, PAGE.to_owned())
}

async fn submit(
    State(state): State<SetupState>,
    headers: HeaderMap,
    Form(form): Form<SetupForm>,
) -> Response {
    if !host_ok(&state, &headers)
        || headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) != Some(state.origin.as_str())
    {
        return info(StatusCode::FORBIDDEN, "Invalid host or origin.");
    }
    let Ok(_guard) = state.lock.try_lock() else {
        return info(
            StatusCode::CONFLICT,
            "A setup request is already in progress.",
        );
    };
    if Instant::now() >= state.deadline || state.attempts.load(Ordering::SeqCst) >= MAX_ATTEMPTS {
        return info(
            StatusCode::GONE,
            "Setup expired or locked. Restart locally.",
        );
    }
    let code = Zeroizing::new(form.code);
    let token = Zeroizing::new(form.bot_token);
    let pass = Zeroizing::new(form.passphrase);
    let confirm = Zeroizing::new(form.confirmation);
    if !bool::from(code.as_bytes().ct_eq(state.code.as_bytes())) {
        let failures = state.attempts.fetch_add(1, Ordering::SeqCst) + 1;
        if failures >= MAX_ATTEMPTS {
            state.handle.graceful_shutdown(Some(Duration::from_secs(2)));
        }
        return info(StatusCode::UNAUTHORIZED, "Invalid setup code.");
    }
    if *pass != *confirm {
        return info(StatusCode::BAD_REQUEST, "Passphrases do not match.");
    }
    let result = tokio::time::timeout(
        Duration::from_secs(60),
        super::save_setup(
            &state.paths,
            form.language,
            form.guild_id.trim(),
            token.trim(),
            &pass,
        ),
    )
    .await;
    match result {
        Ok(Ok(())) => {
            state.handle.graceful_shutdown(Some(Duration::from_secs(5)));
            info(StatusCode::OK, "Setup complete / Einrichtung abgeschlossen. The temporary server is shutting down. Start 'westmarch run'.")
        }
        Ok(Err(err)) => info(StatusCode::BAD_REQUEST, &err.to_string()),
        Err(_) => info(
            StatusCode::GATEWAY_TIMEOUT,
            "Setup timed out. Check local diagnostics before retrying.",
        ),
    }
}

fn suitable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unique_local(),
    }
}

pub async fn run(
    paths: Paths,
    bind: Option<IpAddr>,
    port: u16,
    cert: Option<PathBuf>,
    key: Option<PathBuf>,
) -> Result<()> {
    let _setup_lock = super::setup_lock(&paths)?;
    let tls = cert.is_some() && key.is_some();
    if cert.is_some() != key.is_some() || port == 0 {
        bail!("Specify both TLS files and a nonzero port");
    }
    let detected = if_addrs::get_if_addrs().unwrap_or_default();
    let mut candidates: Vec<IpAddr> = detected
        .iter()
        .map(|i| i.ip())
        .filter(|ip| matches!(ip, IpAddr::V4(v) if v.is_private()))
        .collect();
    candidates.sort_unstable();
    candidates.dedup();
    let ip = bind.unwrap_or_else(|| {
        if tls && candidates.len() == 1 {
            candidates[0]
        } else {
            IpAddr::V4(Ipv4Addr::LOCALHOST)
        }
    });
    if !suitable(ip) || (!ip.is_loopback() && !tls) {
        bail!("Only loopback or a private LAN address with TLS is permitted");
    }
    if !ip.is_loopback() && !detected.iter().any(|iface| iface.ip() == ip) {
        bail!("Bind address is not a local interface");
    }
    let addr = SocketAddr::new(ip, port);
    let origin = format!("{}://{}", if tls { "https" } else { "http" }, addr);
    let handle = Handle::new();
    let mut random = [0u8; 32];
    OsRng
        .try_fill_bytes(&mut random)
        .map_err(|_| anyhow!("Secure random source failed"))?;
    let code = Arc::new(Zeroizing::new(hex::encode(random)));
    let state = SetupState {
        paths,
        host: addr.to_string(),
        origin: origin.clone(),
        code: Arc::clone(&code),
        deadline: Instant::now() + LIFETIME,
        attempts: Arc::new(AtomicUsize::new(0)),
        lock: Arc::new(Mutex::new(())),
        handle: handle.clone(),
    };
    let app = Router::new()
        .route("/", get(page).post(submit))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(state);
    let timeout_handle = handle.clone();
    tokio::spawn(async move {
        tokio::select! { _ = tokio::time::sleep(LIFETIME) => {}, _ = tokio::signal::ctrl_c() => {} }
        timeout_handle.graceful_shutdown(Some(Duration::from_secs(5)));
    });
    let listen_handle = handle.clone();
    tokio::spawn(async move {
        if listen_handle.listening().await.is_some() {
            println!("Temporary setup / Temporäre Einrichtung: {origin}");
            println!(
                "Single-use setup code / Einmaliger Einrichtungscode: {}",
                code.as_str()
            );
            println!("Expires in 15 minutes; Ctrl+C closes the server.");
        }
    });
    if let (Some(cert), Some(key)) = (cert, key) {
        let config = RustlsConfig::from_pem_file(cert, key)
            .await
            .map_err(|_| anyhow!("Invalid TLS certificate or key file"))?;
        axum_server::tls_rustls::bind_rustls(addr, config)
            .handle(handle)
            .serve(app.into_make_service())
            .await?;
    } else {
        axum_server::bind(addr)
            .handle(handle)
            .serve(app.into_make_service())
            .await?;
    }
    println!("Local setup server stopped / Lokaler Einrichtungsserver beendet.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_bind_addresses() {
        assert!(suitable("127.0.0.1".parse().unwrap()));
        assert!(suitable("192.168.1.5".parse().unwrap()));
        assert!(!suitable("0.0.0.0".parse().unwrap()));
        assert!(!suitable("8.8.8.8".parse().unwrap()));
    }
}
