//! Website for administrators, part of the running bot. It shows the same
//! pages as Discord, see `Panel::web`.
//!
//! - `login`  one-time codes and sessions
//! - `api`    requests of the page in the browser
//!
//! Protection: private addresses only, exact Host/Origin checks, a code that
//! Discord shows privately, and a new check of the person for every request.
//!
//! NOTE: Plain HTTP on purpose, because nobody can get a trusted certificate
//! for an address like 192.168.0.5. Therefore the website never contains the
//! bot token or the passphrase, and must not be offered to the internet.
mod api;
mod login;

pub use login::Logins;

use crate::{
    discord::Bot,
    setup_web::{listen, Site, FALLBACK_PORTS},
};
use anyhow::Result;
use axum::{
    extract::{Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::task::JoinHandle;

/// How often to compare the settings, which takes no measurable time.
const CHECK_SETTINGS: Duration = Duration::from_secs(5);
/// How often to look for changed network addresses, e.g. after a new lease.
const CHECK_NETWORK: Duration = Duration::from_secs(60);

pub(crate) struct Website {
    bot: Arc<Bot>,
    site: Site,
}

/// The website at one address of this computer.
struct Server {
    ip: IpAddr,
    url: String,
    task: JoinHandle<()>,
}

/// Open and close the website according to the settings, until aborted.
///
/// NOTE: Problems are only printed. The bot must keep working in Discord when
/// a port is taken or the network is down.
pub async fn run(bot: Arc<Bot>) {
    let mut servers: Vec<Server> = Vec::new();
    let mut current_port = None;
    let mut network_checked: Option<Instant> = None;
    loop {
        let settings = bot.panel.community.settings().website.clone();
        let port = settings.enabled.then_some(settings.port);
        let changed = port != current_port;
        if changed {
            for server in servers.drain(..) {
                close(server).await;
            }
            current_port = port;
        }
        let due = network_checked.is_none_or(|time| time.elapsed() >= CHECK_NETWORK);
        if changed || due {
            network_checked = Some(Instant::now());
            if let Some(port) = port {
                update(&bot, &mut servers, port).await;
            }
            let urls = servers.iter().map(|server| server.url.clone()).collect();
            bot.panel.logins.set_addresses(urls);
        }
        tokio::time::sleep(CHECK_SETTINGS).await;
    }
}

/// Serve exactly the addresses this computer has right now.
async fn update(bot: &Arc<Bot>, servers: &mut Vec<Server>, port: u16) {
    let wanted = local_addresses();
    let (keep, gone): (Vec<_>, Vec<_>) = servers
        .drain(..)
        .partition(|server| wanted.contains(&server.ip) && !server.task.is_finished());
    *servers = keep;
    for server in gone {
        close(server).await;
    }
    for ip in wanted {
        if servers.iter().any(|server| server.ip == ip) {
            continue;
        }
        let opened = listen(ip, port, &FALLBACK_PORTS).and_then(|l| open(Arc::clone(bot), l));
        match opened {
            Ok(server) => {
                println!("Website / Webseite: {}", server.url);
                servers.push(server);
            }
            Err(_) => eprintln!(
                "The website could not be opened at {ip}. / Die Webseite konnte unter {ip} nicht geöffnet werden."
            ),
        }
    }
}

async fn close(server: Server) {
    server.task.abort();
    // Wait until the port is free again. The result only says "aborted".
    let _ = server.task.await;
}

/// NOTE: Private addresses and loopback only, never "all interfaces". On a
/// rented server the website would otherwise be open to the whole internet.
/// Sorted in a way that addresses for other devices come first.
fn local_addresses() -> BTreeSet<IpAddr> {
    let mut addresses: BTreeSet<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .iter()
        .map(|interface| interface.ip())
        .filter(|ip| matches!(ip, IpAddr::V4(v) if v.is_private()))
        .collect();
    addresses.insert(Ipv4Addr::LOCALHOST.into());
    addresses
}

fn open(bot: Arc<Bot>, listener: TcpListener) -> Result<Server> {
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?;
    let site = Site::new(address, false);
    let url = site.url();
    let app = router(Arc::new(Website { bot, site }));
    let server = axum_server::from_tcp(listener)?;
    let task = tokio::spawn(async move {
        let app = app.into_make_service_with_connect_info::<SocketAddr>();
        // The next check opens it again after an error.
        let _ = server.serve(app).await;
    });
    let ip = address.ip();
    Ok(Server { ip, url, task })
}

fn router(website: Arc<Website>) -> Router {
    let file = |kind: &'static str, content: &'static str| {
        get(move || async move { ([(header::CONTENT_TYPE, kind)], content) })
    };
    let html = file("text/html; charset=utf-8", include_str!("index.html"));
    let script = file("text/javascript; charset=utf-8", include_str!("app.js"));
    let style = file("text/css; charset=utf-8", include_str!("style.css"));
    Router::new()
        .route("/", html)
        .route("/app.js", script)
        .route("/style.css", style)
        .nest("/api/v1", api::routes())
        .layer(middleware::from_fn_with_state(
            Arc::clone(&website),
            protect,
        ))
        .with_state(website)
}

/// Checks and headers for everything the website serves.
async fn protect(State(website): State<Arc<Website>>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let mut response = if !website.site.accepts_host(request.uri(), headers) {
        let text = "Open exactly the address shown in Discord. / Bitte genau die Adresse aus Discord öffnen.";
        (StatusCode::FORBIDDEN, text).into_response()
    } else if request.method() != Method::GET && !website.site.accepts_origin(headers) {
        StatusCode::FORBIDDEN.into_response()
    } else {
        next.run(request).await
    };
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CACHE_CONTROL, "no-store"),
        // NOTE: Pictures arrive inside of answers, hence `data:`.
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src data:; form-action 'none'; base-uri 'none'; frame-ancestors 'none'"),
        (header::REFERRER_POLICY, "same-origin"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Open the website for tests, at a free port of this computer.
    pub(crate) fn open_for_test(bot: Arc<Bot>) -> String {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        open(bot, listener).unwrap().url
    }

    #[test]
    fn only_private_addresses_are_served() {
        let addresses = local_addresses();
        assert!(addresses.contains(&IpAddr::from(Ipv4Addr::LOCALHOST)));
        assert!(addresses.iter().all(|ip| match ip {
            IpAddr::V4(v) => v.is_private() || v.is_loopback(),
            IpAddr::V6(_) => false,
        }));
    }
}
