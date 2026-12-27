//! One-time codes and sessions of the website.
//!
//! NOTE: Everything is in memory only. A restart signs everybody out, and
//! nothing on the disk could be used to sign in. Codes and tokens are kept as
//! hashes, so that they cannot leak through a memory dump or a log either.
use super::{connections::visitor, InternetState};
use anyhow::{anyhow, Result};
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use westmarch_core::{guild::refusal, settings::Origin};

const CODE_LIFETIME: Duration = Duration::from_secs(5 * 60);
/// Without any request for this long, a session ends.
const SESSION_IDLE: Duration = Duration::from_secs(24 * 60 * 60);
const SESSION_LIFETIME: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Wrong codes allowed within `FAILURE_WINDOW`, per visitor and for all.
///
/// NOTE: A code has 40 random bits. Even at the limit for all visitors,
/// guessing one of ten valid codes would take about 1,000 years.
const MAX_FAILURES: usize = 10;
const MAX_FAILURES_TOTAL: usize = 2000;
const FAILURE_WINDOW: Duration = Duration::from_secs(10 * 60);

/// Without characters that look alike, such as 0 and O.
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LENGTH: usize = 8;

type Hash = [u8; 32];

fn hash(text: &str) -> Hash {
    Sha256::digest(text.as_bytes()).into()
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| anyhow!("Secure random source failed"))?;
    Ok(bytes)
}

struct Code {
    user: u64,
    expires: Instant,
}

/// Through which door somebody comes in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrance {
    pub origin: Origin,
    /// Address of the portal, if it is not our own website.
    pub portal: Option<String>,
}

struct Session {
    user: u64,
    /// NOTE: A session works only where it was started. Otherwise a token from
    /// the unencrypted local network could be used from the internet.
    entrance: Entrance,
    ends: Instant,
    last_used: Instant,
    /// A file sent in advance for the next form.
    upload: Option<Vec<u8>>,
}

#[derive(Default)]
struct State {
    codes: HashMap<Hash, Code>,
    sessions: HashMap<Hash, Session>,
    failures: Vec<(Instant, Origin, IpAddr)>,
    /// Where the website can be opened. Empty while it is not running.
    addresses: Vec<String>,
    /// Address on the internet, if wanted.
    internet: Option<(String, InternetState)>,
}

impl State {
    fn forget_expired(&mut self, now: Instant) {
        self.codes.retain(|_, code| code.expires > now);
        self.sessions
            .retain(|_, s| s.ends > now && now.duration_since(s.last_used) < SESSION_IDLE);
        self.failures
            .retain(|(time, ..)| now.duration_since(*time) < FAILURE_WINDOW);
    }
}

/// Shared by the website and the Discord menu, which shows the codes.
#[derive(Default)]
pub struct Logins(Mutex<State>);

impl Logins {
    fn state(&self) -> MutexGuard<'_, State> {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.forget_expired(Instant::now());
        state
    }

    pub fn set_addresses(&self, addresses: Vec<String>) {
        self.state().addresses = addresses;
    }

    pub fn addresses(&self) -> Vec<String> {
        self.state().addresses.clone()
    }

    pub fn set_internet(&self, internet: Option<(String, InternetState)>) {
        self.state().internet = internet;
    }

    pub fn set_internet_state(&self, new: InternetState) {
        if let Some((_, state)) = &mut self.state().internet {
            *state = new;
        }
    }

    pub fn internet(&self) -> Option<(String, InternetState)> {
        self.state().internet.clone()
    }

    /// A new code for a person whom Discord has identified, like `ABCD-EFGH`.
    /// It replaces the previous one.
    pub fn new_code(&self, user: u64) -> Result<String> {
        let letters = random::<CODE_LENGTH>()?.map(|b| ALPHABET[usize::from(b) % ALPHABET.len()]);
        let code: String = letters.map(char::from).iter().collect();
        let mut state = self.state();
        state.codes.retain(|_, code| code.user != user);
        let expires = Instant::now() + CODE_LIFETIME;
        state.codes.insert(hash(&code), Code { user, expires });
        Ok(format!("{}-{}", &code[..4], &code[4..]))
    }

    /// Exchange a code for the token of a new session. Works only once.
    pub fn redeem(&self, code: &str, entrance: &Entrance, from: IpAddr) -> Result<(String, u64)> {
        let from = visitor(from);
        let origin = entrance.origin;
        let mut state = self.state();
        // Counted separately, so that strangers cannot lock out the people in
        // the local network.
        let failures = state.failures.iter().filter(|(_, o, _)| *o == origin);
        let own = failures.clone().filter(|(.., ip)| *ip == from).count();
        if own >= MAX_FAILURES || failures.count() >= MAX_FAILURES_TOTAL {
            return Err(refusal(
                "Zu viele falsche Codes. Bitte in zehn Minuten noch einmal versuchen.",
                "Too many wrong codes. Please try again in ten minutes.",
            ));
        }
        // People may leave out the hyphen or type small letters.
        let code: String = code
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect();
        let now = Instant::now();
        let Some(Code { user, .. }) = state.codes.remove(&hash(&code)) else {
            state.failures.push((now, origin, from));
            return Err(refusal(
                "Dieser Code ist falsch oder abgelaufen. In Discord gibt es einen neuen.",
                "This code is wrong or has expired. Get a new one in Discord.",
            ));
        };
        let token = hex::encode(random::<32>()?);
        let session = Session {
            user,
            entrance: entrance.clone(),
            ends: now + SESSION_LIFETIME,
            last_used: now,
            upload: None,
        };
        state.sessions.insert(hash(&token), session);
        Ok((token, user))
    }

    /// The person behind a token, if the session is still valid.
    pub fn user(&self, token: &str, entrance: &Entrance) -> Option<u64> {
        let mut state = self.state();
        let session = state.sessions.get_mut(&hash(token))?;
        if session.entrance != *entrance {
            return None;
        }
        session.last_used = Instant::now();
        Some(session.user)
    }

    pub fn sign_out(&self, token: &str) {
        self.state().sessions.remove(&hash(token));
    }

    /// End all sessions of a person, for example after losing a phone.
    pub fn sign_out_everywhere(&self, user: u64) {
        let mut state = self.state();
        state.codes.retain(|_, code| code.user != user);
        state.sessions.retain(|_, session| session.user != user);
    }

    pub fn keep_upload(&self, token: &str, content: Vec<u8>) {
        if let Some(session) = self.state().sessions.get_mut(&hash(token)) {
            session.upload = Some(content);
        }
    }

    pub fn take_upload(&self, token: &str) -> Option<Vec<u8>> {
        self.state().sessions.get_mut(&hash(token))?.upload.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAN: &Entrance = &Entrance {
        origin: Origin::LocalNetwork,
        portal: None,
    };
    const INTERNET: &Entrance = &Entrance {
        origin: Origin::Internet,
        portal: None,
    };
    const HOME: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 0, 2));

    #[test]
    fn codes_work_once_and_only_the_latest() {
        let logins = Logins::default();
        let old = logins.new_code(5).unwrap();
        let code = logins.new_code(5).unwrap();
        assert!(logins.redeem(&old, LAN, HOME).is_err());
        let typed = code.replace('-', " ").to_lowercase();
        let (token, user) = logins.redeem(&typed, LAN, HOME).unwrap();
        assert_eq!(user, 5);
        assert!(logins.redeem(&code, LAN, HOME).is_err());
        assert_eq!(logins.user(&token, LAN), Some(5));
        assert_eq!(logins.user(&code, LAN), None);

        let code = logins.new_code(5).unwrap();
        let (other, _) = logins.redeem(&code, LAN, HOME).unwrap();
        logins.sign_out(&token);
        assert_eq!(
            (logins.user(&token, LAN), logins.user(&other, LAN)),
            (None, Some(5))
        );
        logins.sign_out_everywhere(5);
        assert_eq!(logins.user(&other, LAN), None);
    }

    #[test]
    fn guessing_is_stopped_per_address() {
        let logins = Logins::default();
        for _ in 0..MAX_FAILURES {
            assert!(logins.redeem("AAAA-AAAA", LAN, HOME).is_err());
        }
        let code = logins.new_code(5).unwrap();
        assert!(logins.redeem(&code, LAN, HOME).is_err());
        let other = "192.168.0.3".parse().unwrap();
        assert!(logins.redeem(&code, LAN, other).is_ok());
    }

    #[test]
    fn local_network_and_internet_are_separate() {
        let logins = Logins::default();
        let code = logins.new_code(5).unwrap();
        let (token, _) = logins.redeem(&code, LAN, HOME).unwrap();
        assert_eq!(logins.user(&token, INTERNET), None);
        assert_eq!(logins.user(&token, LAN), Some(5));
        // Strangers cannot lock out the people at home.
        for number in 0..MAX_FAILURES_TOTAL {
            let ip = std::net::Ipv4Addr::from_bits(number as u32).into();
            assert!(logins.redeem("AAAA-AAAA", INTERNET, ip).is_err());
        }
        let code = logins.new_code(5).unwrap();
        assert!(logins.redeem(&code, INTERNET, HOME).is_err());
        assert!(logins.redeem(&code, LAN, HOME).is_ok());
    }

    #[test]
    fn everything_expires() {
        let logins = Logins::default();
        let code = logins.new_code(5).unwrap();
        let (token, _) = logins.redeem(&code, LAN, HOME).unwrap();
        logins.new_code(6).unwrap();
        let mut state = logins.state();
        let now = Instant::now();
        state.forget_expired(now + CODE_LIFETIME);
        assert!(state.codes.is_empty() && state.sessions.len() == 1);
        state.forget_expired(now + SESSION_IDLE + CODE_LIFETIME);
        assert!(state.sessions.is_empty());
        drop(state);
        assert_eq!(logins.user(&token, LAN), None);
    }
}
