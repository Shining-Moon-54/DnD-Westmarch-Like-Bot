//! Temporary setup website: independent of Discord and the website of the running bot.
//!
//! Protection: local addresses only, TLS outside of loopback, a random one-time
//! code from the console, exact Host/Origin checks, limited attempts and time.
use crate::{
    cli::SetupWebArgs,
    credentials::{begin_setup, verify_and_save},
    lan::{self, Certificate, HttpsOnly},
};
use anyhow::{anyhow, bail, Context, Result};
use axum::{
    extract::{DefaultBodyLimit, Form, State},
    http::{header, HeaderMap, StatusCode, Uri},
    response::{Html, IntoResponse, Response},
    routing::get,
    Router,
};
use axum_server::{tls_rustls::RustlsConfig, Handle};
use rand_core::{OsRng, RngCore};
use serde::Deserialize;
use std::{
    collections::HashMap,
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener},
    path::Path,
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
    settings::Feature,
    setup::SetupData,
    ORIGINAL,
};
use zeroize::Zeroizing;

const DEFAULT_PORT: u16 = 8088;
/// Easy to remember ports, tried in this order if the preferred one is taken.
/// NOTE: Browsers block some ports (e.g. 6000, 5060); check before adding one.
pub(crate) const FALLBACK_PORTS: [u16; 6] = [4040, 5050, 6060, 7070, 8080, 9090];
const LIFETIME: Duration = Duration::from_secs(15 * 60);
const MAX_ATTEMPTS: usize = 8;
const PAGE: &str = include_str!("setup.html");

/// The only addresses under which the website answers.
pub(crate) struct Site {
    /// Accepted `Host` values, e.g. `127.0.0.1:8088`.
    hosts: Vec<String>,
    scheme: &'static str,
}

impl Site {
    pub(crate) fn new(addr: SocketAddr, tls: bool) -> Self {
        let (scheme, default_port) = if tls { ("https", 443) } else { ("http", 80) };
        let mut hosts = vec![addr.to_string()];
        if addr.port() == default_port {
            // Browsers leave out the default port of the scheme.
            hosts.push(match addr.ip() {
                IpAddr::V4(ip) => ip.to_string(),
                IpAddr::V6(ip) => format!("[{ip}]"),
            });
        }
        Self { hosts, scheme }
    }

    /// Encrypted website under a name instead of an address of this computer.
    pub(crate) fn for_domain(domain: &str) -> Self {
        Self {
            hosts: vec![domain.to_owned()],
            scheme: "https",
        }
    }

    pub(crate) fn url(&self) -> String {
        format!("{}://{}", self.scheme, self.hosts[0])
    }

    fn is_host(&self, value: &str) -> bool {
        self.hosts.iter().any(|host| host == value)
    }

    /// Reject requests for foreign host names (DNS rebinding).
    ///
    /// NOTE: HTTP/2 sends the host as part of the URI and has no Host header.
    /// If a request contains both, both must be correct.
    pub(crate) fn accepts_host(&self, uri: &Uri, headers: &HeaderMap) -> bool {
        let authority = uri.authority().map(|a| a.as_str());
        let host = headers.get(header::HOST).map(|v| v.to_str().unwrap_or(""));
        let mut given = authority.into_iter().chain(host).peekable();
        given.peek().is_some() && given.all(|value| self.is_host(value))
    }

    /// Accept form posts only from our own page (cross-site request forgery).
    pub(crate) fn accepts_origin(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .and_then(|origin| origin.strip_prefix(self.scheme)?.strip_prefix("://"))
            .is_some_and(|host| self.is_host(host))
    }
}

struct SetupState {
    paths: Paths,
    site: Site,
    code: Zeroizing<String>,
    deadline: Instant,
    failed_attempts: AtomicUsize,
    /// Held while a submission is processed; only one runs at a time.
    busy: Mutex<()>,
    handle: Handle<SocketAddr>,
}

#[derive(Deserialize)]
struct SetupForm {
    code: Zeroizing<String>,
    bot_token: Zeroizing<String>,
    guild_id: String,
    language: Language,
    passphrase: Zeroizing<String>,
    confirmation: Zeroizing<String>,
    /// One entry for every ticked feature, named by its ID.
    #[serde(flatten)]
    ticked: HashMap<String, String>,
}

fn reply(status: StatusCode, html: String) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"),
            // NOTE: Not "no-referrer": browsers would then send "Origin: null"
            // with the form, and our own origin check would reject it.
            (header::REFERRER_POLICY, "same-origin"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Html(html),
    )
        .into_response()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Small page with a single message.
fn info(status: StatusCode, message: &str) -> Response {
    reply(status, format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Westmarch setup</title><h1>Westmarch setup</h1><p>{}</p><p><a href=\"/\">Setup</a></p><p><a href=\"{ORIGINAL}\">Original project</a></p></html>", escape(message)))
}

async fn page(State(state): State<Arc<SetupState>>, uri: Uri, headers: HeaderMap) -> Response {
    if !state.site.accepts_host(&uri, &headers) {
        return info(
            StatusCode::FORBIDDEN,
            "Invalid host. Open exactly the address shown in the console. / Bitte genau die Adresse aus der Konsole öffnen.",
        );
    }
    if Instant::now() >= state.deadline {
        return info(StatusCode::GONE, "Setup expired. Restart locally.");
    }
    reply(StatusCode::OK, PAGE.to_owned())
}

async fn submit(
    State(state): State<Arc<SetupState>>,
    uri: Uri,
    headers: HeaderMap,
    Form(form): Form<SetupForm>,
) -> Response {
    if !state.site.accepts_host(&uri, &headers) || !state.site.accepts_origin(&headers) {
        return info(StatusCode::FORBIDDEN, "Invalid host or origin.");
    }
    let Ok(_guard) = state.busy.try_lock() else {
        return info(
            StatusCode::CONFLICT,
            "A setup request is already in progress.",
        );
    };
    if Instant::now() >= state.deadline
        || state.failed_attempts.load(Ordering::SeqCst) >= MAX_ATTEMPTS
    {
        return info(
            StatusCode::GONE,
            "Setup expired or locked. Restart locally.",
        );
    }
    // Constant-time comparison: the response time must not reveal the code.
    if !bool::from(form.code.as_bytes().ct_eq(state.code.as_bytes())) {
        let failures = state.failed_attempts.fetch_add(1, Ordering::SeqCst) + 1;
        if failures >= MAX_ATTEMPTS {
            state.handle.graceful_shutdown(Some(Duration::from_secs(2)));
        }
        return info(StatusCode::UNAUTHORIZED, "Invalid setup code.");
    }
    if *form.passphrase != *form.confirmation {
        return info(StatusCode::BAD_REQUEST, "Passphrases do not match.");
    }
    let Ok(guild_id) = form.guild_id.trim().parse() else {
        return info(StatusCode::BAD_REQUEST, "Invalid server ID");
    };
    let data = SetupData {
        language: form.language,
        guild_id,
        token: Zeroizing::new(form.bot_token.trim().to_owned()),
        passphrase: form.passphrase,
    };
    let mut features = Feature::OPTIONAL.to_vec();
    features.retain(|feature| form.ticked.contains_key(feature.id()));
    match verify_and_save(&state.paths, data, features).await {
        Ok(()) => {
            state.handle.graceful_shutdown(Some(Duration::from_secs(5)));
            info(StatusCode::OK, "Setup complete / Einrichtung abgeschlossen. The temporary server is shutting down. Start 'westmarch run'.")
        }
        Err(err) => info(StatusCode::BAD_REQUEST, &err.to_string()),
    }
}

/// Loopback and private LAN addresses only, never public or "all interfaces".
fn suitable(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unique_local(),
    }
}

/// Use the requested address, or the only private LAN address if TLS is
/// configured, or loopback.
fn choose_ip(requested: Option<IpAddr>, tls: bool) -> Result<IpAddr> {
    let interfaces: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .iter()
        .map(|interface| interface.ip())
        .collect();
    let mut private: Vec<IpAddr> = interfaces
        .iter()
        .copied()
        .filter(|ip| matches!(ip, IpAddr::V4(v) if v.is_private()))
        .collect();
    private.sort_unstable();
    private.dedup();

    let ip = match (requested, private.as_slice()) {
        (Some(ip), _) => ip,
        (None, [only]) if tls => *only,
        _ => Ipv4Addr::LOCALHOST.into(),
    };
    if !suitable(ip) || (!ip.is_loopback() && !tls) {
        bail!("Only loopback or a private LAN address with TLS (--lan) is permitted / Nur Loopback oder eine private Adresse mit TLS (--lan) ist erlaubt");
    }
    if !ip.is_loopback() && !interfaces.contains(&ip) {
        bail!("Bind address is not a local interface");
    }
    Ok(ip)
}

/// Open the preferred port, or the first free fallback port.
pub(crate) fn listen(ip: IpAddr, preferred: u16, fallbacks: &[u16]) -> Result<TcpListener> {
    for port in std::iter::once(preferred).chain(fallbacks.iter().copied()) {
        match TcpListener::bind((ip, port)) {
            Ok(listener) => {
                if port != preferred {
                    println!("Port {preferred} is not available, using {port}. / Port {preferred} ist nicht verfügbar, verwende {port}.");
                }
                return Ok(listener);
            }
            // In use, or (ports below 1024) not permitted for normal users.
            Err(e) if matches!(e.kind(), ErrorKind::AddrInUse | ErrorKind::PermissionDenied) => {}
            Err(e) => return Err(e).context("Cannot open the port"),
        }
    }
    bail!("No free port found. Choose one with --port. / Kein freier Port gefunden, bitte mit --port wählen.")
}

/// Certificate from files of the operator.
async fn load_certificate(cert: &Path, key: &Path) -> Result<RustlsConfig> {
    RustlsConfig::from_pem_file(cert, key)
        .await
        .map_err(|_| anyhow!("Invalid TLS certificate or key file"))
}

/// How to continue when the browser runs on another computer.
fn print_loopback_hint(port: u16) {
    println!(
        "\nThis address works only on this computer. From another one in the home network: / Diese Adresse funktioniert nur auf diesem Computer. Von einem anderen im Heimnetz aus:
  westmarch setup-web --lan
  ssh -L {port}:127.0.0.1:{port} USER@HOST   (SSH tunnel, then open the address above / SSH-Tunnel, dann die Adresse oben öffnen)
  westmarch setup                          (without a browser / ohne Browser)\n"
    );
}

fn random_code() -> Result<Zeroizing<String>> {
    let mut random = Zeroizing::new([0u8; 32]);
    OsRng
        .try_fill_bytes(random.as_mut())
        .map_err(|_| anyhow!("Secure random source failed"))?;
    Ok(Zeroizing::new(hex::encode(*random)))
}

pub async fn run(paths: Paths, args: SetupWebArgs) -> Result<()> {
    let preferred = args.port.unwrap_or(DEFAULT_PORT);
    if args.tls_cert.is_some() != args.tls_key.is_some() || preferred == 0 {
        bail!("Specify both TLS files and a nonzero port");
    }
    let mut tls = match args.tls_cert.zip(args.tls_key) {
        Some((cert, key)) => Some(load_certificate(&cert, &key).await?),
        None => None,
    };
    let requested = match args.bind {
        None if args.lan => Some(lan::choose_address()?),
        bind => bind,
    };
    let ip = choose_ip(requested, args.lan || tls.is_some())?;
    let mut fingerprint = None;
    if args.lan {
        let certificate = Certificate::generate(&[ip], LIFETIME)?;
        fingerprint = Some(certificate.fingerprint());
        tls = Some(certificate.tls_config().await?);
    }
    let (_setup_lock, _) = begin_setup(&paths)?;
    let listener = listen(ip, preferred, &FALLBACK_PORTS)?;
    listener.set_nonblocking(true)?;

    let handle = Handle::new();
    let state = Arc::new(SetupState {
        paths,
        site: Site::new(listener.local_addr()?, tls.is_some()),
        code: random_code()?,
        deadline: Instant::now() + LIFETIME,
        failed_attempts: AtomicUsize::new(0),
        busy: Mutex::new(()),
        handle: handle.clone(),
    });
    // The port is already open here, so the address can be shown right away.
    let url = state.site.url();
    println!("Temporary setup / Temporäre Einrichtung: {url}");
    if let Some(fingerprint) = fingerprint {
        println!("Certificate / Zertifikat (SHA-256): {fingerprint}");
        println!("The browser will warn, because this certificate was made just now. Continue only if it shows the same SHA-256 value. / Der Browser warnt, weil das Zertifikat gerade erst erzeugt wurde. Nur fortfahren, wenn er denselben SHA-256-Wert zeigt.");
    }
    if tls.is_none() {
        print_loopback_hint(listener.local_addr()?.port());
    }
    println!(
        "Single-use setup code / Einmaliger Einrichtungscode: {}",
        *state.code
    );
    println!("Expires in 15 minutes; Ctrl+C closes the server.");

    let app = Router::new()
        .route("/", get(page).post(submit))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(state)
        .into_make_service();
    let timeout_handle = handle.clone();
    tokio::spawn(async move {
        tokio::select! {
            () = tokio::time::sleep(LIFETIME) => {}
            () = crate::shutdown_signal() => {}
        }
        timeout_handle.graceful_shutdown(Some(Duration::from_secs(5)));
    });
    if let Some(config) = tls {
        axum_server::from_tcp(listener)?
            .acceptor(HttpsOnly::new(config, &url))
            .handle(handle)
            .serve(app)
            .await?;
    } else {
        axum_server::from_tcp(listener)?
            .handle(handle)
            .serve(app)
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
        assert!(!suitable("2001:db8::1".parse().unwrap()));
        // Also refused with TLS, no matter if this computer has the address.
        for public in ["0.0.0.0", "::", "8.8.8.8", "2001:db8::1", "169.254.1.1"] {
            assert!(choose_ip(Some(public.parse().unwrap()), true).is_err());
        }
        // A private address needs TLS.
        assert!(choose_ip(Some("192.168.1.5".parse().unwrap()), false).is_err());
    }

    fn accepts(site: &Site, uri: &str, host: Option<&str>) -> bool {
        let mut headers = HeaderMap::new();
        if let Some(host) = host {
            headers.insert(header::HOST, host.parse().unwrap());
        }
        site.accepts_host(&uri.parse().unwrap(), &headers)
    }

    pub(crate) fn accepts_origin(site: &Site, origin: &str) -> bool {
        let mut headers = HeaderMap::new();
        headers.insert(header::ORIGIN, origin.parse().unwrap());
        site.accepts_origin(&headers)
    }

    #[test]
    fn page_states_the_passphrase_minimum() {
        let min = westmarch_core::vault::MIN_PASSPHRASE_CHARS;
        assert_eq!(PAGE.matches(&format!("minlength=\"{min}\"")).count(), 2);
        assert!(PAGE.contains(&format!("mindestens {min} Zeichen")));
        assert!(PAGE.contains(&format!("at least {min} characters")));
    }

    #[test]
    fn page_offers_every_optional_feature() {
        for feature in Feature::OPTIONAL {
            assert!(PAGE.contains(&format!("type=\"checkbox\" name=\"{}\"", feature.id())));
        }
        let form = "code=1&bot_token=t&guild_id=2&language=de&passphrase=p&confirmation=p&maps=on";
        let form: SetupForm = serde_urlencoded::from_str(form).unwrap();
        assert_eq!(form.ticked.into_keys().collect::<Vec<_>>(), ["maps"]);
    }

    #[test]
    fn default_ports_may_be_omitted() {
        for (addr, tls, short) in [
            ("127.0.0.1:80", false, "127.0.0.1"),
            ("192.168.1.5:443", true, "192.168.1.5"),
            ("[::1]:80", false, "[::1]"),
            ("[::1]:443", true, "[::1]"),
        ] {
            let site = Site::new(addr.parse().unwrap(), tls);
            let scheme = if tls { "https" } else { "http" };
            for host in [addr, short] {
                assert!(accepts(&site, "/", Some(host)));
                assert!(accepts_origin(&site, &format!("{scheme}://{host}")));
            }
            assert!(!accepts(&site, "/", Some(&format!("{short}:81"))));
        }
    }

    #[test]
    fn foreign_hosts_and_origins_are_rejected() {
        let site = Site::new("127.0.0.1:443".parse().unwrap(), false);
        // 443 is not the default port of plain HTTP.
        assert!(!accepts(&site, "/", Some("127.0.0.1")));
        assert!(!accepts(&site, "/", None));
        assert!(!accepts(&site, "/", Some("attacker.invalid")));
        // HTTP/2 form, and a request that contradicts itself.
        assert!(accepts(&site, "http://127.0.0.1:443/", None));
        assert!(!accepts(&site, "http://attacker.invalid/", None));
        assert!(!accepts(
            &site,
            "http://attacker.invalid/",
            Some("127.0.0.1:443")
        ));
        for origin in [
            "null",
            "https://127.0.0.1:443",
            "http://127.0.0.1",
            "http://attacker.invalid",
            "http://127.0.0.1:443.attacker.invalid",
        ] {
            assert!(!accepts_origin(&site, origin), "{origin}");
        }
    }

    #[test]
    fn busy_port_falls_back_to_the_next_free_one() {
        let ip = IpAddr::from(Ipv4Addr::LOCALHOST);
        let reserve = || TcpListener::bind((ip, 0)).unwrap();
        let (busy, also_busy, free) = (reserve(), reserve(), reserve());
        let port = |l: &TcpListener| l.local_addr().unwrap().port();
        let (first, second, third) = (port(&busy), port(&also_busy), port(&free));
        drop(free);
        let listener = listen(ip, first, &[second, third]).unwrap();
        assert_eq!(port(&listener), third);
        assert!(listen(ip, first, &[second]).is_err());
    }
}
