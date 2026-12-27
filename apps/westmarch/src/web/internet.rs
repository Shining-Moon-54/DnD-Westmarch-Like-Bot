//! The website on the internet: an own port, a certificate for the domain, and
//! what administrators are told about it.
//!
//! NOTE: Nobody is an administrator here, see `Website::person`. A stolen phone
//! or a mistake of a player must not be enough to change the bot.
use super::{certificate::Keeper, connections::Limited, router, Website};
use crate::{discord::Bot, download, setup_web::Site};
use anyhow::Result;
use axum_server::tls_rustls::{RustlsAcceptor, RustlsConfig};
use instant_acme::LetsEncrypt;
use std::{
    io::ErrorKind,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener},
    sync::Arc,
    time::Duration,
};
use tokio::task::JoinHandle;
use westmarch_core::settings::Origin;

const CHECK_CERTIFICATE: Duration = Duration::from_secs(60 * 60);
/// NOTE: Let's Encrypt refuses a domain after five failed checks per hour.
const RETRY_SOON: Duration = Duration::from_secs(15 * 60);
const QUICK_RETRIES: u32 = 8;
const RETRY_LATER: Duration = Duration::from_secs(6 * 60 * 60);

/// Why the website is not reachable. NOTE: Own texts, never those of others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    PortTaken,
    /// The operating system does not let the program use the port.
    PortForbidden,
    /// The authority itself could not be reached, or did not understand us.
    Authority,
    /// Our account at the authority is not valid anymore.
    Account,
    /// The domain has no address.
    Name,
    /// The domain has an address, but nobody answers there.
    Unreachable,
    /// Somebody else answers at the domain.
    WrongAnswer,
    TooMany,
    /// The authority may not issue certificates for this domain.
    Forbidden,
    Disk,
}

impl Problem {
    /// German and English.
    pub fn texts(self) -> (&'static str, &'static str) {
        match self {
            Self::PortTaken => (
                "Der Port für das Internet ist belegt. Bitte in den Einstellungen einen anderen wählen und im Router anpassen.",
                "The port for the internet is taken. Please choose another one in the settings and change it in the router.",
            ),
            Self::PortForbidden => (
                "Der Bot darf den Port für das Internet nicht benutzen. Ports unter 1024 brauchen unter Linux eine Erlaubnis, siehe Anleitung.",
                "The bot is not allowed to use the port for the internet. On Linux, ports below 1024 need a permission, see the guide.",
            ),
            Self::Authority | Self::Account => (
                "Let's Encrypt konnte kein Zertifikat ausstellen. Der Bot versucht es weiter.",
                "Let's Encrypt could not issue a certificate. The bot keeps trying.",
            ),
            Self::Name => (
                "Die Domain gibt es nicht oder sie hat noch keine Adresse. Bitte beim Anbieter der Domain prüfen.",
                "The domain does not exist or has no address yet. Please check it with the provider of the domain.",
            ),
            Self::Unreachable => (
                "Unter der Domain antwortet niemand. Bitte prüfen: Leitet der Router Port 443 an den Bot weiter, und zeigt die Domain auf deinen Anschluss?",
                "Nobody answers at the domain. Please check: does the router forward port 443 to the bot, and does the domain point to your connection?",
            ),
            Self::WrongAnswer => (
                "Unter der Domain antwortet ein anderes Gerät oder Programm. Bitte die Weiterleitung von Port 443 im Router prüfen, auch für IPv6.",
                "Another device or program answers at the domain. Please check how the router forwards port 443, also for IPv6.",
            ),
            Self::TooMany => (
                "Let's Encrypt erlaubt gerade keine weiteren Versuche. Der Bot versucht es später noch einmal.",
                "Let's Encrypt does not allow more attempts right now. The bot tries again later.",
            ),
            Self::Forbidden => (
                "Für diese Domain darf Let's Encrypt keine Zertifikate ausstellen. Bitte eine andere Domain verwenden.",
                "Let's Encrypt may not issue certificates for this domain. Please use another domain.",
            ),
            Self::Disk => (
                "Das Zertifikat konnte nicht gespeichert werden. Bitte den freien Speicherplatz prüfen.",
                "The certificate could not be saved. Please check the free disk space.",
            ),
        }
    }
}

impl From<&instant_acme::Problem> for Problem {
    fn from(problem: &instant_acme::Problem) -> Self {
        let kind = problem.r#type.as_deref().unwrap_or_default();
        match kind.rsplit(':').next().unwrap_or_default() {
            "dns" => Self::Name,
            "connection" => Self::Unreachable,
            "tls" | "unauthorized" | "incorrectResponse" => Self::WrongAnswer,
            "rateLimited" => Self::TooMany,
            "caa" | "rejectedIdentifier" => Self::Forbidden,
            "accountDoesNotExist" => Self::Account,
            _ => Self::Authority,
        }
    }
}

impl From<instant_acme::Error> for Problem {
    fn from(error: instant_acme::Error) -> Self {
        match error {
            instant_acme::Error::Api(problem) => Self::from(&problem),
            _ => Self::Authority,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Waiting for the first certificate.
    Preparing,
    Ready,
    Failed(Problem),
}

/// The running website of one domain.
pub struct Internet {
    domain: String,
    port: u16,
    tasks: Vec<JoinHandle<()>>,
}

impl Internet {
    /// Open the port and get a certificate in the background.
    pub fn open(bot: &Arc<Bot>, domain: &str, port: u16) -> Result<Self, Problem> {
        let listeners = listen(port)?;
        Self::prepare(bot, domain, listeners).map_err(|_| Problem::Authority)
    }

    fn prepare(bot: &Arc<Bot>, domain: &str, listeners: Vec<TcpListener>) -> Result<Self> {
        let client = download::authority_client()?;
        let file = bot.panel.modules.paths().certificate();
        let directory = LetsEncrypt::Production.url();
        let keeper = Keeper::open(domain, file, directory, client)?;
        Self::serve(bot, domain, listeners, keeper)
    }

    pub(super) fn serve(
        bot: &Arc<Bot>,
        domain: &str,
        listeners: Vec<TcpListener>,
        keeper: Keeper,
    ) -> Result<Self> {
        let port = listeners
            .first()
            .map_or(Ok(0), |l| l.local_addr().map(|a| a.port()))?;
        let website = Arc::new(Website {
            bot: Arc::clone(bot),
            site: Site::for_domain(domain),
            origin: Origin::Internet,
        });
        let app = router(website).into_make_service_with_connect_info::<SocketAddr>();
        let tls = RustlsConfig::from_config(keeper.tls_config()?);
        let gate = Limited::new(RustlsAcceptor::new(tls));
        let mut tasks = Vec::new();
        for listener in listeners {
            listener.set_nonblocking(true)?;
            let server = axum_server::from_tcp(listener)?.acceptor(gate.clone());
            let app = app.clone();
            tasks.push(tokio::spawn(async move {
                let _ = server.serve(app).await;
            }));
        }
        tasks.push(tokio::spawn(keep_certificate(Arc::clone(bot), keeper)));
        Ok(Self {
            domain: domain.to_owned(),
            port,
            tasks,
        })
    }

    /// Whether it already runs with these settings.
    pub fn is(&self, domain: &str, port: u16) -> bool {
        self.domain == domain && self.port == port && !self.tasks.iter().any(|t| t.is_finished())
    }

    pub async fn close(self) {
        for task in self.tasks {
            task.abort();
            // Wait until the port is free again.
            let _ = task.await;
        }
    }
}

/// NOTE: All addresses on purpose. The router decides what arrives from the
/// internet, and on a rented server the address is a public one anyway.
/// Linux usually accepts IPv4 at the IPv6 address too; Windows needs both.
fn listen(port: u16) -> Result<Vec<TcpListener>, Problem> {
    let ipv6 = TcpListener::bind((Ipv6Addr::UNSPECIFIED, port));
    if matches!(&ipv6, Err(error) if error.kind() == ErrorKind::AddrInUse) {
        return Err(Problem::PortTaken);
    }
    let ipv4 = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port));
    match (ipv6, ipv4) {
        // Some systems have IPv6 switched off.
        (Err(_), Err(error)) if error.kind() == ErrorKind::PermissionDenied => {
            Err(Problem::PortForbidden)
        }
        (Err(_), Err(_)) => Err(Problem::PortTaken),
        (ipv6, ipv4) => Ok(ipv6.into_iter().chain(ipv4).collect()),
    }
}

/// Get the first certificate, then renew it in time.
async fn keep_certificate(bot: Arc<Bot>, mut keeper: Keeper) {
    let mut failures = 0;
    let logins = &bot.panel.logins;
    if keeper.has_certificate() {
        logins.set_internet_state(State::Ready);
    }
    loop {
        if !keeper.is_due() {
            tokio::time::sleep(CHECK_CERTIFICATE).await;
            continue;
        }
        let Err(problem) = keeper.renew().await else {
            failures = 0;
            logins.set_internet_state(State::Ready);
            println!("New certificate for the website. / Neues Zertifikat für die Webseite.");
            continue;
        };
        let (de, en) = problem.texts();
        eprintln!("{en} / {de}");
        // The old certificate still works for some weeks.
        if !keeper.has_certificate() {
            logins.set_internet_state(State::Failed(problem));
        }
        failures += 1;
        tokio::time::sleep(if failures < QUICK_RETRIES {
            RETRY_SOON
        } else {
            RETRY_LATER
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_port_is_reported() {
        let taken = listen(0).unwrap();
        let port = taken[0].local_addr().unwrap().port();
        assert_eq!(listen(port).unwrap_err(), Problem::PortTaken);
    }

    #[test]
    fn answers_of_the_authority_become_own_texts() {
        let problem = |kind: &str| {
            Problem::from(&instant_acme::Problem {
                r#type: Some(format!("urn:ietf:params:acme:error:{kind}")),
                detail: None,
                status: None,
                subproblems: Vec::new(),
            })
        };
        assert_eq!(problem("connection"), Problem::Unreachable);
        assert_eq!(problem("dns"), Problem::Name);
        assert_eq!(problem("rateLimited"), Problem::TooMany);
        assert_eq!(problem("somethingNew"), Problem::Authority);
    }
}
