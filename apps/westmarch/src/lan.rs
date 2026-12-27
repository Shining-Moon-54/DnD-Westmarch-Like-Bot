//! Encrypted access from the home network: which address, a certificate made on
//! the spot, and the redirect from `http://` to `https://` on the same port.
//!
//! NOTE: Knows nothing about the setup, so that other websites of the bot can
//! use it as well.
use anyhow::{anyhow, bail, Context, Result};
use axum_server::{
    accept::Accept,
    tls_rustls::{RustlsAcceptor, RustlsConfig},
};
use rcgen::{
    CertificateParams, DnType, ExtendedKeyUsagePurpose, KeyPair, KeyUsagePurpose, SanType,
};
use sha2::{Digest, Sha256};
use std::{
    future::Future,
    io::{self, BufRead, ErrorKind, IsTerminal, Write},
    net::IpAddr,
    pin::Pin,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use zeroize::Zeroizing;

/// Tolerance for a wrong clock; a Raspberry Pi may start with an old time.
const CLOCK_TOLERANCE: Duration = Duration::from_secs(24 * 60 * 60);
/// First byte of every TLS connection ("handshake record").
const TLS_HANDSHAKE: u8 = 0x16;
/// Time for the first byte, and for the whole answer to a plain HTTP request.
const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
/// Enough for the method; longer request lines need not be read completely.
const REQUEST_START: usize = 1024;
/// Most of a refused request that is read and thrown away.
const DISCARD_LIMIT: u64 = 64 * 1024;

/// An address of this computer and the name of its network interface.
struct Interface {
    name: String,
    ip: IpAddr,
}

/// Private IPv4 addresses of this computer (192.168.x.x, 10.x.x.x, 172.16-31.x.x).
fn private_interfaces() -> Vec<Interface> {
    let mut found: Vec<Interface> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|interface| Interface {
            ip: interface.ip(),
            name: interface.name,
        })
        .filter(|interface| matches!(interface.ip, IpAddr::V4(ip) if ip.is_private()))
        .collect();
    found.sort_by_key(|interface| interface.ip);
    found.dedup_by_key(|interface| interface.ip);
    found
}

/// The private address of this computer. Asks if there are several, because
/// VPNs and containers have private addresses, too.
pub fn choose_address() -> Result<IpAddr> {
    let stdin = io::stdin();
    let input = stdin.is_terminal().then(|| stdin.lock());
    select(&private_interfaces(), input)
}

/// `input` is missing if nobody can answer, e.g. when started by a service.
fn select(found: &[Interface], input: Option<impl BufRead>) -> Result<IpAddr> {
    match found {
        [] => bail!("No private network address found. / Keine private Netzwerkadresse gefunden."),
        [only] => return Ok(only.ip),
        _ => {}
    }
    println!("Several private addresses / Mehrere private Adressen:");
    for (number, interface) in found.iter().enumerate() {
        println!("  {}) {} ({})", number + 1, interface.ip, interface.name);
    }
    let Some(mut input) = input else {
        bail!("Choose one of them with --bind. / Bitte eine davon mit --bind wählen.");
    };
    loop {
        print!("Number / Nummer (1-{}): ", found.len());
        io::stdout().flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            bail!("No address chosen. / Keine Adresse gewählt.");
        }
        let number = line.trim().parse::<usize>().ok();
        if let Some(interface) = number.and_then(|n| found.get(n.checked_sub(1)?)) {
            return Ok(interface.ip);
        }
    }
}

/// A self-signed certificate for addresses of this computer.
///
/// NOTE: The private key exists only in memory. Nobody else can read it, and it
/// disappears with the program, even after a crash or a power failure.
pub struct Certificate {
    der: Vec<u8>,
    key: Zeroizing<Vec<u8>>,
}

impl Certificate {
    pub fn generate(addresses: &[IpAddr], lifetime: Duration) -> Result<Self> {
        let mut params = CertificateParams::default();
        // Browsers compare the address only with this list, not with the name.
        params.subject_alt_names = addresses.iter().copied().map(SanType::IpAddress).collect();
        params
            .distinguished_name
            .push(DnType::CommonName, "Westmarch (local network)");
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let now = SystemTime::now();
        params.not_before = (now - CLOCK_TOLERANCE).into();
        params.not_after = (now + lifetime + CLOCK_TOLERANCE).into();

        let failed = |_| anyhow!("Cannot create a certificate");
        let key = KeyPair::generate().map_err(failed)?;
        let certificate = params.self_signed(&key).map_err(failed)?;
        Ok(Self {
            der: certificate.der().to_vec(),
            key: Zeroizing::new(key.serialize_der()),
        })
    }

    /// SHA-256 value in the notation of browsers, e.g. `0A:1B:...`.
    pub fn fingerprint(&self) -> String {
        let bytes = Sha256::digest(&self.der);
        let pairs: Vec<String> = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
        pairs.join(":")
    }

    pub async fn tls_config(&self) -> Result<RustlsConfig> {
        RustlsConfig::from_der(vec![self.der.clone()], self.key.to_vec())
            .await
            .context("Cannot use the certificate")
    }
}

/// Accepts TLS connections and sends plain HTTP requests to the HTTPS address.
#[derive(Clone)]
pub struct HttpsOnly {
    tls: RustlsAcceptor,
    /// NOTE: Always our own address, never the Host header of the request;
    /// otherwise others could use the redirect to lead people elsewhere.
    url: Arc<str>,
}

impl HttpsOnly {
    /// `url` is the own address without a path, e.g. `https://192.168.0.5:8088`.
    pub fn new(config: RustlsConfig, url: &str) -> Self {
        Self {
            tls: RustlsAcceptor::new(config),
            url: url.into(),
        }
    }
}

impl<S: Send + 'static> Accept<TcpStream, S> for HttpsOnly {
    type Stream = <RustlsAcceptor as Accept<TcpStream, S>>::Stream;
    type Service = S;
    type Future = Pin<Box<dyn Future<Output = io::Result<(Self::Stream, S)>> + Send>>;

    fn accept(&self, stream: TcpStream, service: S) -> Self::Future {
        let Self { tls, url } = self.clone();
        Box::pin(async move {
            let mut first = [0];
            // Only look at the byte; the TLS handshake needs it again.
            let length = tokio::time::timeout(HTTP_TIMEOUT, stream.peek(&mut first)).await??;
            if length == 1 && first[0] == TLS_HANDSHAKE {
                return tls.accept(stream, service).await;
            }
            tokio::time::timeout(HTTP_TIMEOUT, answer_http(stream, &url)).await??;
            // Plain HTTP never reaches the website itself.
            Err(ErrorKind::ConnectionAborted.into())
        })
    }
}

/// Redirect page views; refuse everything that could carry input.
async fn answer_http(mut stream: TcpStream, url: &str) -> io::Result<()> {
    let mut start = Vec::with_capacity(REQUEST_START);
    while start.len() < REQUEST_START && !start.contains(&b'\n') {
        if stream.read_buf(&mut start).await? == 0 {
            break;
        }
    }
    let page_view = start.starts_with(b"GET ") || start.starts_with(b"HEAD ");
    let (status, location) = if page_view {
        // NOTE: Not "301": browsers would remember it after the setup is over.
        ("307 Temporary Redirect", format!("Location: {url}/\r\n"))
    } else {
        ("403 Forbidden", String::new())
    };
    let text = format!("Only HTTPS / Nur HTTPS: {url}/\n");
    let body = if start.starts_with(b"HEAD ") {
        ""
    } else {
        &text
    };
    let answer = format!(
        "HTTP/1.1 {status}\r\n{location}Content-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{body}",
        text.len()
    );
    stream.write_all(answer.as_bytes()).await?;
    stream.shutdown().await?;
    // NOTE: Closing with unread data resets the connection, and the browser
    // would show an error instead of our answer.
    let mut rest = stream.take(DISCARD_LIMIT);
    tokio::io::copy(&mut rest, &mut tokio::io::sink()).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{
        client::{danger::ServerCertVerifier, WebPkiServerVerifier},
        pki_types::{CertificateDer, ServerName, UnixTime},
        RootCertStore,
    };

    const LIFETIME: Duration = Duration::from_secs(15 * 60);

    fn interfaces(addresses: &[&str]) -> Vec<Interface> {
        let interface = |ip: &&str| Interface {
            name: "test0".into(),
            ip: ip.parse().unwrap(),
        };
        addresses.iter().map(interface).collect()
    }

    #[test]
    fn several_addresses_need_a_choice() {
        let nobody = None::<&[u8]>;
        let one = interfaces(&["192.168.0.5"]);
        let two = interfaces(&["10.0.0.5", "192.168.0.5"]);
        assert!(select(&[], nobody).is_err());
        assert_eq!(select(&one, nobody).unwrap(), one[0].ip);
        assert!(select(&two, nobody).is_err());
        // Wrong answers are asked again; the end of the input is an error.
        assert_eq!(select(&two, Some(&b"0\n3\nx\n2\n"[..])).unwrap(), two[1].ip);
        assert!(select(&two, Some(&b"3\n"[..])).is_err());
    }

    #[test]
    fn only_private_addresses_are_offered() {
        for interface in private_interfaces() {
            assert!(matches!(interface.ip, IpAddr::V4(ip) if ip.is_private()));
        }
    }

    /// Would a client that trusts this certificate accept it for `ip`?
    fn valid_for(certificate: &Certificate, ip: &str, time: SystemTime) -> bool {
        crate::install_crypto_provider();
        let provider = rustls::crypto::CryptoProvider::get_default()
            .unwrap()
            .clone();
        let der = CertificateDer::from(certificate.der.clone());
        let mut roots = RootCertStore::empty();
        roots.add(der.clone()).unwrap();
        let verifier = WebPkiServerVerifier::builder_with_provider(roots.into(), provider)
            .build()
            .unwrap();
        let name = ServerName::from(ip.parse::<IpAddr>().unwrap());
        let time = UnixTime::since_unix_epoch(time.duration_since(SystemTime::UNIX_EPOCH).unwrap());
        verifier
            .verify_server_cert(&der, &[], &name, &[], time)
            .is_ok()
    }

    #[test]
    fn certificate_is_valid_only_for_its_addresses_and_a_short_time() {
        let addresses = ["192.168.0.5".parse().unwrap(), "fd00::5".parse().unwrap()];
        let certificate = Certificate::generate(&addresses, LIFETIME).unwrap();
        let now = SystemTime::now();
        assert!(valid_for(&certificate, "192.168.0.5", now));
        assert!(valid_for(&certificate, "fd00::5", now));
        assert!(!valid_for(&certificate, "192.168.0.6", now));
        assert!(!valid_for(
            &certificate,
            "192.168.0.5",
            now + 3 * CLOCK_TOLERANCE
        ));
    }

    #[test]
    fn every_certificate_has_its_own_key() {
        let addresses = ["192.168.0.5".parse().unwrap()];
        let first = Certificate::generate(&addresses, LIFETIME).unwrap();
        let second = Certificate::generate(&addresses, LIFETIME).unwrap();
        assert_ne!(first.key, second.key);
        assert_ne!(first.fingerprint(), second.fingerprint());
        assert_eq!(first.fingerprint().len(), 32 * 3 - 1);
    }
}
