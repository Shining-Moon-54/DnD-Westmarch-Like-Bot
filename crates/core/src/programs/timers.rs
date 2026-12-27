//! Timers of programs. They are saved together with the other changes and stay
//! until the program has worked on them.
use super::{check_length, Call, Installed, MAX_ACTION};
use crate::{
    guild::{now, Guild, Time},
    modules::Permission,
    store::{Read, WriteTx},
};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// For each module.
const MAX_TIMERS: usize = 25;
/// NOTE: Keeps a module from occupying the computer without a break.
const MIN_WAIT: Time = 60;
/// After an error. Trying again at once would fill the terminal with errors.
const RETRY_WAIT: Time = 60 * 60;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timer {
    pub module: String,
    pub action: String,
    pub time: Time,
}

fn prefix(module: &str) -> String {
    format!("module-timer/{module}/")
}

fn load(tx: &impl Read, prefix: &str) -> Result<Vec<Timer>> {
    let timers = tx.raw_all(prefix)?;
    let timers = timers
        .iter()
        .map(|bytes| Ok(serde_json::from_slice(bytes)?));
    timers.collect()
}

pub(super) fn save(
    tx: &mut WriteTx,
    module: &str,
    timers: BTreeMap<String, Option<Time>>,
) -> Result<()> {
    if timers.is_empty() {
        return Ok(());
    }
    for (action, time) in timers {
        let key = prefix(module) + &action;
        let module = module.to_owned();
        let timer = time.map(|time| Timer {
            module,
            action,
            time,
        });
        let timer = timer.map(|timer| serde_json::to_vec(&timer)).transpose()?;
        tx.put_raw(&key, timer.as_deref())?;
    }
    ensure!(
        load(tx, &prefix(module))?.len() <= MAX_TIMERS,
        "The module has more than {MAX_TIMERS} timers"
    );
    Ok(())
}

impl Call {
    pub(super) fn set_timer(&mut self, action: String, time: Option<Time>) -> Result<Value> {
        self.require(Permission::Timers)?;
        check_length(&action, MAX_ACTION, "The action of a timer")?;
        let time = time.map(|time| time.max(now() + MIN_WAIT));
        self.timers.insert(action, time);
        Ok(Value::Null)
    }
}

impl Guild {
    /// Timers that have run out, oldest first.
    pub fn due_timers(&self, now: Time) -> Result<Vec<Timer>> {
        let mut timers = self.db.read(|tx| load(tx, "module-timer/"))?;
        timers.retain(|timer| timer.time <= now);
        timers.sort_by_key(|timer| timer.time);
        Ok(timers)
    }

    /// Try again later, because the module has failed.
    pub fn postpone_timer(&self, module: &Installed, action: &str, now: Time) -> Result<()> {
        let timers = [(action.to_owned(), Some(now + RETRY_WAIT))];
        self.db
            .write(|tx| save(tx, &module.package.id, timers.into()))
    }
}
