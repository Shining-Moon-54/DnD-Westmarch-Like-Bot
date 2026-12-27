//! Certificate for the website on the internet, from Let's Encrypt.
//!
//! The authority checks that the domain leads here: it opens a TLS connection
//! to port 443 of the domain and expects a special certificate (TLS-ALPN-01,
//! RFC 8737). So only this one port is needed, and no second server.
use super::internet::Problem;
use anyhow::{anyhow, Result};
use axum::{
    body::{to_bytes, Body, Bytes},
    http::{Request, Response},
};
use instant_acme::{
    Account, AccountCredentials, AuthorizationStatus, BodyWrapper, BytesResponse, ChallengeType,
    Error, HttpClient, Identifier, NewAccount, NewOrder, Order, OrderStatus, RetryPolicy,
};
use rcgen::{CertificateParams, CustomExtension, DistinguishedName, KeyPair};
use rustls::{
    crypto::{ring::sign::any_supported_type, CryptoProvider},
    pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
    server::{ClientHello, ResolvesServerCert},
    sign::CertifiedKey,
    ServerConfig,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{Arc, PoisonError, RwLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use westmarch_core::config::{atomic_write, read_text_limit};
use zeroize::Zeroizing;

/// How the authority announces that it wants the special certificate.
const CHALLENGE_PROTOCOL: &[u8] = b"acme-tls/1";
/// NOTE: Certificates are valid for 64 days from 2027 on and for 45 days from
/// 2028 on. This leaves more than two weeks to repair a problem.
const RENEW_AFTER: Duration = Duration::from_secs(28 * 24 * 60 * 60);
const MAX_FILE: usize = 256 * 1024;
/// Requests to the authority are small.
const MAX_BODY: usize = 256 * 1024;
const PATIENCE: RetryPolicy = RetryPolicy::new()
    .initial_delay(Duration::from_secs(1))
    .timeout(Duration::from_secs(90));

/// What is kept on the disk, readable by the owner only.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Our account at the authority.
    account: Option<Value>,
    certificate: Option<SavedCertificate>,
}

#[derive(Clone, Serialize, Deserialize)]
struct SavedCertificate {
    domain: String,
    /// Seconds since 1970.
    issued: u64,
    /// PEM text as received.
    chain: String,
    /// PKCS #8, hexadecimal.
    key: Zeroizing<String>,
}

impl SavedCertificate {
    fn load(&self) -> Result<Arc<CertifiedKey>> {
        let invalid = || anyhow!("Invalid certificate");
        let chain: Vec<_> = CertificateDer::pem_slice_iter(self.chain.as_bytes())
            .collect::<Result<_, _>>()
            .map_err(|_| invalid())?;
        if chain.is_empty() {
            return Err(invalid());
        }
        let key = Zeroizing::new(hex::decode(self.key.as_bytes()).map_err(|_| invalid())?);
        let certified = certified(chain, &key)?;
        certified.keys_match().map_err(|_| invalid())?;
        Ok(certified.into())
    }
}

/// `key` is in the format PKCS #8.
fn certified(chain: Vec<CertificateDer<'static>>, key: &[u8]) -> Result<CertifiedKey> {
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(key));
    let key = any_supported_type(&key).map_err(|_| anyhow!("Invalid private key"))?;
    Ok(CertifiedKey::new(chain, key))
}

/// The certificates for new connections; they can change at any time.
#[derive(Default)]
struct Shown {
    website: RwLock<Option<Arc<CertifiedKey>>>,
    /// Only while the authority checks the domain.
    challenge: RwLock<Option<Arc<CertifiedKey>>>,
}

fn replace(place: &RwLock<Option<Arc<CertifiedKey>>>, value: Option<Arc<CertifiedKey>>) {
    *place.write().unwrap_or_else(PoisonError::into_inner) = value;
}

impl std::fmt::Debug for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Shown")
    }
}

impl ResolvesServerCert for Shown {
    fn resolve(&self, hello: ClientHello) -> Option<Arc<CertifiedKey>> {
        let mut protocols = hello.alpn().into_iter().flatten();
        let place = if protocols.any(|protocol| protocol == CHALLENGE_PROTOCOL) {
            &self.challenge
        } else {
            &self.website
        };
        place.read().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Keeps the certificate of one domain up to date.
pub struct Keeper {
    domain: String,
    file: PathBuf,
    saved: Saved,
    shown: Arc<Shown>,
    /// Address of the authority.
    directory: String,
    client: reqwest::Client,
}

impl Keeper {
    /// Continue with the certificate on the disk, if it is for this domain.
    pub fn open(
        domain: &str,
        file: PathBuf,
        directory: &str,
        client: reqwest::Client,
    ) -> Result<Self> {
        // NOTE: A damaged file is replaced. That costs nothing but a new
        // certificate.
        let text = Zeroizing::new(read_text_limit(&file, MAX_FILE).unwrap_or_default());
        let mut saved: Saved = serde_json::from_str(&text).unwrap_or_default();
        let shown = Arc::new(Shown::default());
        saved.certificate = saved.certificate.filter(|c| c.domain == domain);
        match saved.certificate.as_ref().map(SavedCertificate::load) {
            Some(Ok(certificate)) => replace(&shown.website, Some(certificate)),
            _ => saved.certificate = None,
        }
        Ok(Self {
            domain: domain.to_owned(),
            file,
            saved,
            shown,
            directory: directory.to_owned(),
            client,
        })
    }

    pub fn tls_config(&self) -> Result<Arc<ServerConfig>> {
        // Installed at the start of the program.
        let provider = CryptoProvider::get_default().ok_or_else(|| anyhow!("No TLS"))?;
        let mut config = ServerConfig::builder_with_provider(Arc::clone(provider))
            .with_safe_default_protocol_versions()?
            .with_no_client_auth()
            .with_cert_resolver(self.shown.clone());
        config.alpn_protocols = [b"h2", &b"http/1.1"[..], CHALLENGE_PROTOCOL]
            .map(<[u8]>::to_vec)
            .into();
        Ok(Arc::new(config))
    }

    pub fn has_certificate(&self) -> bool {
        self.saved.certificate.is_some()
    }

    /// Whether it is time for a new certificate.
    pub fn is_due(&self) -> bool {
        self.saved.certificate.as_ref().is_none_or(|certificate| {
            let issued = UNIX_EPOCH + Duration::from_secs(certificate.issued);
            // An error means that the clock is wrong, for example after
            // starting a Raspberry Pi. The next check will know better.
            let age = SystemTime::now().duration_since(issued);
            age.is_ok_and(|age| age >= RENEW_AFTER)
        })
    }

    async fn save(&self) -> Result<()> {
        let file = self.file.clone();
        let content = Zeroizing::new(serde_json::to_vec(&self.saved)?);
        tokio::task::spawn_blocking(move || atomic_write(&file, &content)).await?
    }

    /// Get a new certificate and use it from now on.
    pub async fn renew(&mut self) -> Result<(), Problem> {
        let result = self.order().await;
        replace(&self.shown.challenge, None);
        if matches!(&result, Err(Problem::Account)) {
            // The next attempt opens a new account.
            self.saved.account = None;
        }
        let certificate = result?;
        let loaded = certificate.load().map_err(|_| Problem::Authority)?;
        self.saved.certificate = Some(certificate);
        replace(&self.shown.website, Some(loaded));
        self.save().await.map_err(|_| Problem::Disk)
    }

    async fn account(&mut self) -> Result<Account, Problem> {
        let builder = || Account::builder_with_http(Box::new(Http(self.client.clone())));
        if let Some(account) = &self.saved.account {
            let credentials: Result<AccountCredentials, _> =
                serde_json::from_value(account.clone());
            if let Ok(credentials) = credentials {
                return Ok(builder().from_credentials(credentials).await?);
            }
        }
        // The administrator agreed to the terms in the form with the domain.
        let new = NewAccount {
            contact: &[],
            terms_of_service_agreed: true,
            only_return_existing: false,
        };
        let created = builder().create(&new, self.directory.clone(), None);
        let (account, credentials) = created.await?;
        self.saved.account = serde_json::to_value(credentials).ok();
        // Saved now, so that failures do not leave an account behind each time.
        self.save().await.map_err(|_| Problem::Disk)?;
        Ok(account)
    }

    async fn order(&mut self) -> Result<SavedCertificate, Problem> {
        let account = self.account().await?;
        let names = [Identifier::Dns(self.domain.clone())];
        let mut order = account.new_order(&NewOrder::new(&names)).await?;

        let mut authorizations = order.authorizations();
        while let Some(authorization) = authorizations.next().await {
            let mut authorization = authorization?;
            if authorization.status != AuthorizationStatus::Pending {
                continue;
            }
            let mut challenge = authorization
                .challenge(ChallengeType::TlsAlpn01)
                .ok_or(Problem::Authority)?;
            let digest = challenge.key_authorization().digest().as_ref().to_vec();
            let answer = challenge_certificate(&self.domain, &digest);
            replace(
                &self.shown.challenge,
                Some(answer.map_err(|_| Problem::Authority)?),
            );
            challenge.set_ready().await?;
        }
        if order.poll_ready(&PATIENCE).await? != OrderStatus::Ready {
            return Err(refused(&mut order).await);
        }

        let (key, request) = new_key(&self.domain).map_err(|_| Problem::Authority)?;
        order.finalize_csr(&request).await?;
        let chain = order.poll_certificate(&PATIENCE).await?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        Ok(SavedCertificate {
            domain: self.domain.clone(),
            issued: now.unwrap_or_default().as_secs(),
            chain,
            key: Zeroizing::new(hex::encode(&*key)),
        })
    }
}

/// Why the authority did not accept the domain.
async fn refused(order: &mut Order) -> Problem {
    let mut authorizations = order.authorizations();
    while let Some(Ok(mut authorization)) = authorizations.next().await {
        let Ok(state) = authorization.refresh().await else {
            continue;
        };
        if let Some(error) = state.challenges.iter().find_map(|c| c.error.as_ref()) {
            return Problem::from(error);
        }
    }
    Problem::Authority
}

/// Certificate that answers the check of the domain, RFC 8737 section 3.
///
/// NOTE: `keys_match` would refuse it, because rustls does not know the special
/// extension, which has to be marked as critical.
fn challenge_certificate(domain: &str, digest: &[u8]) -> Result<Arc<CertifiedKey>> {
    let mut params = CertificateParams::new([domain.to_owned()])?;
    params.custom_extensions = vec![CustomExtension::new_acme_identifier(digest)];
    let key = KeyPair::generate()?;
    let certificate = params.self_signed(&key)?;
    let certified = certified(vec![certificate.der().clone()], &key.serialize_der())?;
    Ok(certified.into())
}

/// A new private key and the request for its certificate.
fn new_key(domain: &str) -> Result<(Zeroizing<Vec<u8>>, Vec<u8>)> {
    let mut params = CertificateParams::new([domain.to_owned()])?;
    params.distinguished_name = DistinguishedName::new();
    let key = KeyPair::generate()?;
    let request = params.serialize_request(&key)?;
    let request = request.der().to_vec();
    Ok((Zeroizing::new(key.serialize_der()), request))
}

/// Requests to the authority with the same TLS library as everything else.
struct Http(reqwest::Client);

impl HttpClient for Http {
    fn request(
        &self,
        request: Request<BodyWrapper<Bytes>>,
    ) -> Pin<Box<dyn Future<Output = Result<BytesResponse, Error>> + Send>> {
        let client = self.0.clone();
        Box::pin(async move {
            let unreachable = || Error::Str("The certificate authority is not reachable");
            let (parts, body) = request.into_parts();
            let body = to_bytes(Body::new(body), MAX_BODY)
                .await
                .map_err(|_| unreachable())?;
            let request = reqwest::Request::try_from(Request::from_parts(parts, body))
                .map_err(|_| unreachable())?;
            let answer = client.execute(request).await.map_err(|_| unreachable())?;
            Ok(Response::<reqwest::Body>::from(answer).into())
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const DOMAIN: &str = "westmarch.example.org";

    /// A file with a certificate as if it had been issued `age` ago. Returns
    /// the certificate, so that a client can trust it.
    pub(crate) fn save_certificate(file: &std::path::Path, domain: &str, age: Duration) -> String {
        let made = rcgen::generate_simple_self_signed([domain.to_owned()]).unwrap();
        let chain = made.cert.pem();
        let issued = SystemTime::now() - age;
        let saved = Saved {
            account: None,
            certificate: Some(SavedCertificate {
                domain: domain.into(),
                issued: issued.duration_since(UNIX_EPOCH).unwrap().as_secs(),
                chain: chain.clone(),
                key: Zeroizing::new(hex::encode(made.signing_key.serialize_der())),
            }),
        };
        atomic_write(file, &serde_json::to_vec(&saved).unwrap()).unwrap();
        chain
    }

    pub(crate) fn keeper(domain: &str, file: &std::path::Path) -> Keeper {
        // Nobody answers there, and no test may need it.
        let directory = "https://127.0.0.1:1/directory";
        Keeper::open(domain, file.into(), directory, reqwest::Client::new()).unwrap()
    }

    #[test]
    fn certificates_are_reused_until_they_are_due() {
        crate::install_crypto_provider();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("certificate.json");
        let missing = keeper(DOMAIN, &file);
        assert!(missing.is_due() && !missing.has_certificate());

        save_certificate(&file, DOMAIN, Duration::ZERO);
        let fresh = keeper(DOMAIN, &file);
        assert!(!fresh.is_due() && fresh.has_certificate());
        // Another domain needs its own.
        let other = keeper("other.example.org", &file);
        assert!(other.is_due() && !other.has_certificate());

        save_certificate(&file, DOMAIN, RENEW_AFTER);
        let old = keeper(DOMAIN, &file);
        assert!(old.is_due() && old.has_certificate());

        std::fs::write(&file, "{ damaged").unwrap();
        assert!(!keeper(DOMAIN, &file).has_certificate());
    }

    #[tokio::test]
    async fn a_failed_renewal_keeps_the_old_certificate() {
        crate::install_crypto_provider();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("certificate.json");
        save_certificate(&file, DOMAIN, RENEW_AFTER);
        let mut old = keeper(DOMAIN, &file);
        assert_eq!(old.renew().await, Err(Problem::Authority));
        assert!(old.has_certificate());
        assert!(old.shown.website.read().unwrap().is_some());
        assert!(keeper(DOMAIN, &file).has_certificate());
    }

    /// The whole way with a real authority: Pebble, the test server of Let's
    /// Encrypt. `scripts/certificate_test.sh` starts it and runs this test.
    #[tokio::test]
    #[ignore = "needs Pebble, see scripts/certificate_test.sh"]
    async fn certificates_come_from_an_authority() {
        crate::install_crypto_provider();
        let env = |name: &str| std::env::var(name).unwrap();
        let root = std::fs::read(env("PEBBLE_ROOT")).unwrap();
        let client = reqwest::Client::builder()
            .no_proxy()
            .add_root_certificate(reqwest::Certificate::from_pem(&root).unwrap())
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("certificate.json");
        // Resolves to this computer without a DNS server.
        let domain = "localhost";
        let directory = env("PEBBLE_DIRECTORY");
        let open = || Keeper::open(domain, file.clone(), &directory, client.clone()).unwrap();
        let mut keeper = open();

        // Nobody answers yet. Pebble does not say why, unlike Let's Encrypt.
        assert_eq!(keeper.renew().await, Err(Problem::WrongAnswer));
        assert!(!keeper.has_certificate());

        let listener = std::net::TcpListener::bind(env("PEBBLE_TARGET")).unwrap();
        listener.set_nonblocking(true).unwrap();
        let tls = axum_server::tls_rustls::RustlsConfig::from_config(keeper.tls_config().unwrap());
        let server = axum_server::from_tcp_rustls(listener, tls).unwrap();
        tokio::spawn(server.serve(axum::Router::new().into_make_service()));
        assert_eq!(keeper.renew().await, Ok(()));
        assert!(keeper.has_certificate() && !keeper.is_due());
        assert!(keeper.shown.challenge.read().unwrap().is_none());

        // After a restart, certificate and account are still there.
        let mut again = open();
        assert!(again.has_certificate() && !again.is_due());
        let account = again.saved.account.clone();
        assert!(account.is_some());
        again.shown = keeper.shown.clone();
        assert_eq!(again.renew().await, Ok(()));
        assert_eq!(again.saved.account, account);
    }
}
