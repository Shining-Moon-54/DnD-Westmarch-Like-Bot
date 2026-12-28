//! The community data of one Discord server, and what all topics share:
//! who is asking, refusals, the XP history and outgoing messages.
use crate::{
    config::Language,
    economy::Goods,
    maps,
    settings::{self, Feature, Right, Settings},
    store::{Database, Read, Record, WriteTx},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock},
};

/// Seconds since 1970 in UTC. Conversions happen only when showing a time.
pub type Time = i64;

pub fn now() -> Time {
    jiff::Timestamp::now().as_second()
}

/// Entry point for all use cases. The methods are in the file of their topic.
///
/// NOTE: All methods block on the disk. Async code must call them through
/// `tokio::task::spawn_blocking`.
pub struct Guild {
    pub(crate) db: Database,
    /// Copy of the saved settings, because nearly every answer needs them.
    pub(crate) settings: RwLock<Arc<Settings>>,
    /// Held while settings are being changed.
    pub(crate) settings_order: Mutex<()>,
    /// People with undelivered messages, so that the main menu does not have
    /// to look into the database.
    inbox: Mutex<HashSet<u64>>,
    /// Folder with the images of all maps.
    pub(crate) map_folder: PathBuf,
    /// Held while a map is being imported, one after the other.
    pub(crate) map_import: Mutex<()>,
}

impl Guild {
    /// With the local database, and the maps next to it.
    pub fn open(path: &Path) -> Result<Self> {
        Self::new(Database::open(path)?, path.with_file_name("maps"))
    }

    pub fn new(db: Database, map_folder: PathBuf) -> Result<Self> {
        let settings = db.read(settings::load)?;
        let undelivered: Vec<Pending> = db.read(Read::all)?;
        let inbox = undelivered
            .iter()
            .filter_map(Pending::inbox_owner)
            .collect();
        maps::remove_unfinished(&map_folder);
        Ok(Self {
            db,
            settings: RwLock::new(Arc::new(settings)),
            settings_order: Mutex::new(()),
            inbox: Mutex::new(inbox),
            map_folder,
            map_import: Mutex::new(()),
        })
    }
}

/// The person asking, as confirmed by Discord for this very request.
#[derive(Clone, Debug, Default)]
pub struct Actor {
    pub user: u64,
    pub admin: bool,
    pub roles: Vec<u64>,
}

impl Actor {
    fn has(&self, role: Option<u64>) -> bool {
        role.is_some_and(|role| self.roles.contains(&role))
    }

    /// Whether the person may do something administrators can hand out.
    pub fn may(&self, settings: &Settings, right: Right) -> bool {
        match settings.rights.get(&right) {
            Some(roles) => self.admin || self.roles.iter().any(|role| roles.contains(role)),
            None if right.is_for_dms() => self.is_dm(settings),
            None => self.is_moderator(settings),
        }
    }

    /// NOTE: For what a person may do, ask `may`.
    pub fn is_moderator(&self, settings: &Settings) -> bool {
        self.admin || self.has(settings.moderator_role)
    }

    /// NOTE: Says who belongs to the DMs, for contents meant for them. For what
    /// a person may do, ask `may`.
    pub fn is_dm(&self, settings: &Settings) -> bool {
        self.is_moderator(settings) || self.has(settings.dm_role)
    }
}

/// A request that is not allowed or not possible. Unlike other errors, the
/// text is meant for the person asking.
#[derive(Debug)]
pub struct Refusal {
    pub de: String,
    pub en: String,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} / {}", self.de, self.en)
    }
}

impl std::error::Error for Refusal {}

pub fn refusal(de: impl Into<String>, en: impl Into<String>) -> anyhow::Error {
    Refusal {
        de: de.into(),
        en: en.into(),
    }
    .into()
}

pub(crate) fn require(allowed: bool, de: &str, en: &str) -> Result<()> {
    if allowed {
        Ok(())
    } else {
        Err(refusal(de, en))
    }
}

pub(crate) fn require_feature(settings: &Settings, feature: Feature) -> Result<()> {
    require(
        settings.has(feature),
        "Diese Funktion ist ausgeschaltet.",
        "This feature is switched off.",
    )
}

/// NOTE: Public for pages that only hide useless forms. The core checks again.
pub fn require_right(actor: &Actor, settings: &Settings, right: Right) -> Result<()> {
    if actor.may(settings, right) {
        return Ok(());
    }
    let [de, en] = [Language::De, Language::En].map(|lang| right.text(lang));
    Err(refusal(
        format!("Dafür fehlt dir das Recht „{de}“. Administratoren können es vergeben."),
        format!("You need the right \"{en}\" for this. Administrators can grant it."),
    ))
}

/// Check a text from a user: trimmed, not empty, not too long.
pub(crate) fn text(value: &str, max: usize, de: &str, en: &str) -> Result<String> {
    let value = value.trim();
    if !value.chars().any(is_visible) || value.chars().count() > max {
        return Err(refusal(
            format!("{de}: 1 bis {max} Zeichen."),
            format!("{en}: 1 to {max} characters."),
        ));
    }
    Ok(value.to_owned())
}

/// Characters without any width would make a name look empty.
fn is_visible(c: char) -> bool {
    let invisible = matches!(
        c,
        '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{3164}' | '\u{feff}'
    );
    !c.is_whitespace() && !c.is_control() && !invisible
}

/// Data belonging to a person instead of one of their characters.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Account {
    pub user: u64,
    /// Earned as DM. Shared by all characters of the account.
    pub dm_xp: u64,
    #[serde(default, skip_serializing_if = "Goods::is_empty")]
    pub goods: Goods,
    /// How many pieces the person has bought, by shop offer.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub purchases: BTreeMap<u64, u64>,
}

impl Record for Account {
    const KIND: &'static str = "account";
    fn id(&self) -> u64 {
        self.user
    }
}

pub(crate) fn account(tx: &impl Read, user: u64) -> Result<Account> {
    Ok(tx.find(user)?.unwrap_or_else(|| Account {
        user,
        ..Account::default()
    }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    QuestReward,
    LevelUp,
    DmTransfer,
    Correction,
}

/// One XP change. Entries are only ever added, never changed or removed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LedgerEntry {
    pub id: u64,
    pub time: Time,
    pub user: u64,
    /// `None` for the DM balance of the account.
    pub character: Option<u64>,
    pub amount: i64,
    pub balance: u64,
    pub reason: Reason,
    /// Who caused it, and for which quest or why.
    pub by: u64,
    pub quest: Option<u64>,
    #[serde(default)]
    pub note: String,
}

impl Record for LedgerEntry {
    const KIND: &'static str = "ledger";
    fn id(&self) -> u64 {
        self.id
    }
}

/// Description of a change for `book`.
pub(crate) struct Booking<'a> {
    pub user: u64,
    pub character: Option<u64>,
    pub amount: i64,
    pub reason: Reason,
    pub by: u64,
    pub quest: Option<u64>,
    pub note: &'a str,
}

/// Change a balance and record it in the history.
///
/// NOTE: This is the only place where XP may change. Save the changed
/// character or account in the same transaction.
pub(crate) fn book(tx: &mut WriteTx, balance: &mut u64, booking: &Booking) -> Result<()> {
    *balance = balance
        .checked_add_signed(booking.amount)
        .ok_or_else(|| refusal("Nicht genug XP.", "Not enough XP."))?;
    if booking.amount == 0 {
        return Ok(());
    }
    let entry = LedgerEntry {
        id: tx.next_id::<LedgerEntry>()?,
        time: now(),
        user: booking.user,
        character: booking.character,
        amount: booking.amount,
        balance: *balance,
        reason: booking.reason,
        by: booking.by,
        quest: booking.quest,
        note: booking.note.to_owned(),
    };
    tx.save(&entry)
}

/// Work for Discord that follows from a saved change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Task {
    /// Private message to one person.
    Notify { user: u64, text: String },
    /// Message in a channel.
    Post { channel: u64, text: String },
    /// Check these characters and send their links to the DM of the quest.
    Brief { quest: u64, characters: Vec<u64> },
    /// Create or update the public post of a quest.
    ShowQuest(u64),
    /// Create or update the forum post of a rule.
    ShowRule(u64),
}

/// NOTE: Tasks are saved in the same transaction as the change and removed
/// after Discord has confirmed them. Nothing is lost if the bot stops between.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pending {
    pub id: u64,
    pub task: Task,
    /// Delivery failed for good (private messages are blocked). The text is
    /// shown when the person next opens the main menu.
    #[serde(default)]
    pub in_inbox: bool,
}

impl Record for Pending {
    const KIND: &'static str = "pending";
    fn id(&self) -> u64 {
        self.id
    }
}

impl Pending {
    fn inbox_owner(&self) -> Option<u64> {
        match self.task {
            Task::Notify { user, .. } if self.in_inbox => Some(user),
            _ => None,
        }
    }
}

pub(crate) fn enqueue(tx: &mut WriteTx, task: Task) -> Result<()> {
    let id = tx.next_id::<Pending>()?;
    tx.save(&Pending {
        id,
        task,
        in_inbox: false,
    })
}

pub(crate) fn notify(tx: &mut WriteTx, user: u64, de: &str, en: &str) -> Result<()> {
    let settings: Settings = settings::load(tx)?;
    let text = settings.language.text(de, en).to_owned();
    enqueue(tx, Task::Notify { user, text })
}

/// The last version the moderators were told about.
#[derive(Serialize, Deserialize)]
struct AnnouncedVersion(String);

impl Record for AnnouncedVersion {
    const KIND: &'static str = "announced-version";
    /// There is only one.
    fn id(&self) -> u64 {
        0
    }
}

impl Guild {
    /// Write about a new version of the bot in the channel for moderators,
    /// once for each version.
    pub fn announce_version(&self, version: &str, notes: &str) -> Result<()> {
        self.db.write(|tx| {
            let settings = settings::load(tx)?;
            let known: Option<AnnouncedVersion> = tx.find(0)?;
            let is_known = known.is_some_and(|known| known.0 == version);
            let Some(channel) = settings.moderator_channel.filter(|_| !is_known) else {
                return Ok(());
            };
            let (de, en) = (
                format!("⬆️ Es gibt eine neue Version des Bots: {version}\n<{notes}>"),
                format!("⬆️ There is a new version of the bot: {version}\n<{notes}>"),
            );
            let text = settings.language.text(&de, &en).to_owned();
            enqueue(tx, Task::Post { channel, text })?;
            tx.save(&AnnouncedVersion(version.into()))
        })
    }

    /// Process everything whose time has come. Called regularly.
    ///
    /// NOTE: Crafting finishes even while the feature is switched off,
    /// because the ingredients are already paid.
    pub fn process_due(&self, now: Time) -> Result<()> {
        self.process_due_quests(now)?;
        self.queue_briefings(now)?;
        self.expire_trades(now)?;
        self.finish_auctions(now)?;
        self.finish_crafting(now)
    }

    /// Tasks still to be sent, oldest first.
    pub fn pending_tasks(&self) -> Result<Vec<Pending>> {
        let mut tasks: Vec<Pending> = self.db.read(Read::all)?;
        tasks.retain(|t| !t.in_inbox);
        Ok(tasks)
    }

    pub fn finish_task(&self, id: u64) -> Result<()> {
        self.db.write(|tx| tx.delete::<Pending>(id))
    }

    pub fn move_to_inbox(&self, id: u64) -> Result<()> {
        let moved = self.db.write(|tx| {
            let mut pending = tx.find::<Pending>(id)?;
            if let Some(pending) = &mut pending {
                pending.in_inbox = true;
                tx.save(pending)?;
            }
            Ok(pending)
        })?;
        self.inbox().extend(moved.and_then(|p| p.inbox_owner()));
        Ok(())
    }

    fn inbox(&self) -> MutexGuard<'_, HashSet<u64>> {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn forget_inbox(&self) {
        self.inbox().clear();
    }

    /// Answers from memory.
    pub fn has_inbox(&self, user: u64) -> bool {
        self.inbox().contains(&user)
    }

    /// Undelivered messages of a person, with their IDs. They stay until
    /// `clear_inbox`, because the answer can still get lost on its way.
    pub fn read_inbox(&self, user: u64) -> Result<Vec<(u64, String)>> {
        if !self.has_inbox(user) {
            return Ok(Vec::new());
        }
        let mut messages = Vec::new();
        for pending in self.db.read(Read::all::<Pending>)? {
            if pending.inbox_owner() != Some(user) {
                continue;
            }
            if let Task::Notify { text, .. } = pending.task {
                messages.push((pending.id, text));
            }
        }
        Ok(messages)
    }

    /// Delete the messages the person has really seen.
    pub fn clear_inbox(&self, user: u64, seen: &[u64]) -> Result<()> {
        // NOTE: Forget the person first. A message arriving meanwhile adds
        // them again; the other order could lose it from the memory.
        self.inbox().remove(&user);
        let result = self.db.write(|tx| {
            let mut left = false;
            for pending in tx.all::<Pending>()? {
                if pending.inbox_owner() != Some(user) {
                    continue;
                }
                if seen.contains(&pending.id) {
                    tx.delete::<Pending>(pending.id)?;
                } else {
                    left = true;
                }
            }
            Ok(left)
        });
        if *result.as_ref().unwrap_or(&true) {
            self.inbox().insert(user);
        }
        result.map(|_| ())
    }

    pub fn account(&self, user: u64) -> Result<Account> {
        self.db.read(|tx| account(tx, user))
    }

    /// The latest XP changes of a character, newest first.
    pub fn history(&self, character: u64, limit: usize) -> Result<Vec<LedgerEntry>> {
        self.db
            .read(|tx| tx.latest(limit, |e: &LedgerEntry| e.character == Some(character)))
    }
}
