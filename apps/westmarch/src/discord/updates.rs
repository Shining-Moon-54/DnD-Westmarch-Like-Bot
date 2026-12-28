//! Mentions new versions to administrators, if that is switched on. Installing
//! them is up to the operator, see `crate::update`.
use super::{panel::Panel, ui::Context, Bot};
use crate::update;
use anyhow::Result;
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use westmarch_core::settings::Feature;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// How often the bot looks whether hints have been switched on.
const PAUSE: Duration = Duration::from_secs(10 * 60);

/// Version and address of its notes, as soon as one is known.
#[derive(Default)]
pub struct NewVersion(Mutex<Option<(String, String)>>);

impl NewVersion {
    pub fn set(&self, version: String, notes: String) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((version, notes));
    }

    fn get(&self) -> Option<(String, String)> {
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        known.clone()
    }
}

/// Line for the main menu of administrators.
pub fn hint(cx: &Context, panel: &Panel) -> Option<String> {
    if !cx.actor.admin || !cx.settings.has(Feature::UpdateHints) {
        return None;
    }
    let (version, notes) = panel.new_version.get()?;
    let text = cx.t(
        "Neue Version {version}: <{notes}>\nInstallieren auf dem Computer des Bots: `westmarch update`",
        "New version {version}: <{notes}>\nInstall it on the computer of the bot: `westmarch update`",
    );
    let text = text.replace("{version}", &version);
    Some(text.replace("{notes}", &notes))
}

impl Bot {
    async fn look_for_update(self: &Arc<Self>) -> Result<()> {
        let Some(version) = update::newer_version().await? else {
            return Ok(());
        };
        let notes = update::notes(&version);
        let version = version.to_string();
        self.panel.new_version.set(version.clone(), notes.clone());
        let bot = Arc::clone(self);
        let announce = move || bot.panel.community.announce_version(&version, &notes);
        tokio::task::spawn_blocking(announce).await??;
        self.changed.notify_one();
        Ok(())
    }
}

/// Runs until the bot stops. NOTE: GitHub is asked only while the feature is
/// on, and learns nothing but that somebody asks.
pub async fn run(bot: Arc<Bot>) {
    loop {
        let is_on = bot.panel.community.settings().has(Feature::UpdateHints);
        if is_on && bot.look_for_update().await.is_err() {
            eprintln!("Could not look for a new version; trying again tomorrow.");
        }
        tokio::time::sleep(if is_on { DAY } else { PAUSE }).await;
    }
}
