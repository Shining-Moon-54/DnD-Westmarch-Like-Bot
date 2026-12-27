//! What modules with own code do outside of a click: loading from the internet
//! and working when one of their timers has run out.
//!
//! NOTE: Modules never get a network connection. This file decides whether an
//! address is allowed; keep the table in docs/*/architecture.md in step.
use super::{panel::Panel, Bot};
use crate::download::{is_https_host, request};
use anyhow::{bail, Result};
use reqwest::Url;
use std::{sync::Arc, time::Duration};
use westmarch_core::{
    guild::{now, refusal, Actor},
    modules::Installed,
    programs::{Answer, Load, Reply, Request, Timer},
};

/// Large characters of D&D Beyond have about 1 MiB.
const MAX_BYTES: usize = 4 * 1024 * 1024;
/// How often a module may load something before it has to show an answer.
const MAX_LOADS: usize = 3;
const INTERVAL: Duration = Duration::from_secs(30);

fn is_beyond(url: &Url) -> bool {
    let is_character = is_https_host(url, &["character-service.dndbeyond.com"])
        && url.path().starts_with("/character/v5/character/");
    is_character || is_https_host(url, &["dndbeyond.com", "www.dndbeyond.com"])
}

/// Where a module may go, starting with a certain address.
#[derive(Clone)]
enum Allowed {
    Beyond,
    /// Everything below the address that an administrator has entered.
    Website(Url),
}

impl Allowed {
    fn contains(&self, url: &Url) -> bool {
        match self {
            Self::Beyond => is_beyond(url),
            // NOTE: `Url` has already resolved `..`, also in encoded form. The
            // path of the website ends with `/`, so `/api` never allows `/apix`.
            Self::Website(website) => {
                url.origin() == website.origin()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.path().starts_with(website.path())
            }
        }
    }
}

/// The complete address, if it is allowed.
fn find_address(load: &Load, website: Option<&str>) -> Result<(Url, Allowed)> {
    let (url, allowed) = if load.is_for_beyond() {
        (Url::parse(&load.address)?, Allowed::Beyond)
    } else {
        let Some(website) = website else {
            bail!("No website");
        };
        let website = Url::parse(website)?;
        let path = load.address.trim_start_matches('/');
        (website.join(path)?, Allowed::Website(website))
    };
    if !allowed.contains(&url) {
        bail!("Address not allowed");
    }
    Ok((url, allowed))
}

/// NOTE: The module learns only that there was no answer. Details could tell
/// it something about the network of the operator.
async fn fetch(load: &Load, website: Option<&str>) -> Reply {
    let loaded = async {
        let (url, allowed) = find_address(load, website)?;
        let allowed = move |url: &Url| allowed.contains(url);
        let key = load.key.as_deref();
        request(url, allowed, load.body.as_ref(), key, MAX_BYTES).await
    };
    let (status, bytes) = loaded.await.unwrap_or_default();
    Reply {
        status,
        text: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

impl Panel {
    /// Let a module work without a click. It may have been disabled meanwhile.
    fn ask_module(&self, actor: &Actor, id: &str, request: Request) -> Result<Answer> {
        let modules = self.modules.snapshot();
        let module = self
            .enabled(id, &modules)
            .ok_or_else(|| refusal("Modul nicht verfügbar.", "Module unavailable."))?;
        self.programs.run(&self.community, actor, module, request)
    }
}

impl Bot {
    async fn ask_module(
        self: &Arc<Self>,
        actor: &Actor,
        module: &str,
        request: Request,
    ) -> Result<Answer> {
        let (bot, actor, module) = (Arc::clone(self), actor.clone(), module.to_owned());
        tokio::task::spawn_blocking(move || bot.panel.ask_module(&actor, &module, request)).await?
    }

    /// Load what the module wants and hand it over, until it answers with
    /// something else.
    pub async fn load_for_module(
        self: &Arc<Self>,
        actor: &Actor,
        module: &str,
        mut load: Load,
        by_timer: bool,
    ) -> Result<Answer> {
        for _ in 0..MAX_LOADS {
            let settings = self.panel.community.settings().module(module);
            let reply = fetch(&load, settings.website.as_deref()).await;
            let request = Request {
                action: load.action,
                reply: Some(reply),
                by_timer,
                ..Request::default()
            };
            match self.ask_module(actor, module, request).await? {
                Answer::Load(next) => load = next,
                answer => return Ok(answer),
            }
        }
        eprintln!("Module {module} failed: it wants to load too often.");
        Err(refusal(
            "Dieses Modul lädt zu oft nach.",
            "This module loads too often.",
        ))
    }

    /// Timers that have run out, of modules that are enabled.
    async fn due_timers(self: &Arc<Self>) -> Result<Vec<(Installed, Timer)>> {
        let bot = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let timers = bot.panel.community.due_timers(now())?;
            if timers.is_empty() {
                return Ok(Vec::new());
            }
            let modules = bot.panel.modules.snapshot();
            let find = |timer: Timer| {
                let module = bot.panel.enabled(&timer.module, &modules)?;
                Some((module.clone(), timer))
            };
            Ok(timers.into_iter().filter_map(find).collect())
        })
        .await?
    }

    /// NOTE: Nobody has clicked, so the module works for an actor without a
    /// Discord ID and without any rights.
    async fn run_timer(self: &Arc<Self>, module: Installed, timer: Timer) -> Result<()> {
        let nobody = Actor::default();
        let request = Request {
            action: timer.action.clone(),
            by_timer: true,
            ..Request::default()
        };
        match self.ask_module(&nobody, &timer.module, request).await {
            Ok(Answer::Load(load)) => {
                // Errors are already in the terminal. The timer is used up.
                let _ = self
                    .load_for_module(&nobody, &timer.module, load, true)
                    .await;
            }
            Ok(_) => {}
            Err(_) => {
                let bot = Arc::clone(self);
                tokio::task::spawn_blocking(move || {
                    let community = &bot.panel.community;
                    community.postpone_timer(&module, &timer.action, now())
                })
                .await??;
            }
        }
        Ok(())
    }

    pub async fn run_due_timers(self: &Arc<Self>) -> Result<()> {
        for (module, timer) in self.due_timers().await? {
            self.run_timer(module, timer).await?;
            // Send what the module has queued.
            self.changed.notify_one();
        }
        Ok(())
    }
}

/// Runs until the bot stops, next to the deliveries: a slow website must not
/// hold back messages.
pub async fn run(bot: Arc<Bot>) {
    loop {
        if bot.run_due_timers().await.is_err() {
            eprintln!("Community data problem: timers of modules did not work.");
        }
        tokio::time::sleep(INTERVAL).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(address: &str, website: Option<&str>) -> Option<String> {
        let load = Load {
            address: address.into(),
            action: "a".into(),
            body: None,
            key: None,
        };
        let found = find_address(&load, website).ok();
        found.map(|(url, _)| url.to_string())
    }

    #[test]
    fn only_the_permitted_addresses_are_loaded() {
        for allowed in [
            "https://character-service.dndbeyond.com/character/v5/character/1",
            "https://www.dndbeyond.com/spells",
            "https://dndbeyond.com/",
        ] {
            assert_eq!(address(allowed, None).as_deref(), Some(allowed));
        }
        for refused in [
            "https://character-service.dndbeyond.com/other",
            "https://www.dndbeyond.com:8443/",
            "https://www.dndbeyond.com@attacker.example/",
            "https://dndbeyond.com.attacker.example/",
            "https://example.org/",
            "scores",
        ] {
            assert_eq!(address(refused, None), None, "{refused}");
        }
    }

    #[test]
    fn modules_stay_below_their_website() {
        let website = Some("https://example.org/api/");
        for (path, complete) in [
            ("scores?level=3", "https://example.org/api/scores?level=3"),
            ("/scores", "https://example.org/api/scores"),
        ] {
            assert_eq!(address(path, website).as_deref(), Some(complete));
        }
        for refused in [
            "../secret",
            "%2e%2e/secret",
            "a/..\\..\\secret",
            "http://example.org/api/",
            "\\\\attacker.example/api/",
            "http://127.0.0.1/api/",
            "file:///etc/passwd",
        ] {
            assert_eq!(address(refused, website), None, "{refused}");
        }
    }
}
