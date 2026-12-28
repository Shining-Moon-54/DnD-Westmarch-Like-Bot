//! Voluntary safety boundaries, separate from accounts and quests.
//! The record is never part of a character, a quest, an AI prompt or a portal
//! summary. The selected quest's DM reads the current, consenting profiles;
//! nothing is copied into the quest, its archive or a notification.
use crate::{
    characters::{self, CharacterStatus},
    guild::{notify, require, Actor, Guild},
    quests::{Application, Quest, QuestStatus},
    store::{Read, Record, WriteTx},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_BOUNDARY_TEXT: usize = 300;
pub(crate) const RECORD_KIND: &str = "personal-boundaries";

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub hard: String,
    pub soft: String,
    pub warnings: String,
    pub notes: String,
    /// Explicit, revocable consent to the DM of a quest the owner is selected for.
    pub share: bool,
}

impl Profile {
    pub fn is_empty(&self) -> bool {
        self.hard.is_empty()
            && self.soft.is_empty()
            && self.warnings.is_empty()
            && self.notes.is_empty()
    }

    fn shared(&self) -> bool {
        self.share && !self.is_empty()
    }

    fn validate(&mut self) -> Result<()> {
        for value in [
            &mut self.hard,
            &mut self.soft,
            &mut self.warnings,
            &mut self.notes,
        ] {
            require(
                value.chars().count() <= MAX_BOUNDARY_TEXT
                    && !value.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')),
                "Jedes Feld darf höchstens 300 Zeichen und keine verborgenen Steuerzeichen enthalten.",
                "Each field may contain at most 300 characters and no hidden control characters.",
            )?;
            *value = value.trim().to_owned();
        }
        if self.is_empty() {
            self.share = false;
        }
        Ok(())
    }
}

/// Exactly one separate record per Discord user. No account/character schema
/// changes are needed. Do not derive Debug: these texts must not be logged.
#[derive(Default, Serialize, Deserialize)]
struct Boundaries {
    user: u64,
    #[serde(default)]
    account: Profile,
    #[serde(default)]
    characters: BTreeMap<u64, Profile>,
}

impl Record for Boundaries {
    const KIND: &'static str = RECORD_KIND;
    fn id(&self) -> u64 {
        self.user
    }
}

impl Boundaries {
    fn load(tx: &impl Read, user: u64) -> Result<Self> {
        Ok(tx.find(user)?.unwrap_or(Self {
            user,
            ..Self::default()
        }))
    }

    fn profile(&self, character: Option<u64>) -> Profile {
        match character {
            None => self.account.clone(),
            Some(id) => self.characters.get(&id).cloned().unwrap_or_default(),
        }
    }

    fn save(&self, tx: &mut WriteTx) -> Result<()> {
        if self.account.is_empty() && self.characters.is_empty() {
            tx.delete::<Self>(self.user)
        } else {
            tx.save(self)
        }
    }
}

/// A selected player's explicitly shared data, for the responsible DM only.
pub struct Shared {
    pub user: u64,
    pub character: String,
    pub account: Option<Profile>,
    pub specific: Option<Profile>,
}

fn active(quest: &Quest) -> bool {
    matches!(quest.status, QuestStatus::Open | QuestStatus::Running)
}

fn check_owner(tx: &impl Read, actor: &Actor, character: Option<u64>) -> Result<()> {
    require(actor.user != 0, "Nicht angemeldet.", "Not signed in.")?;
    if let Some(id) = character {
        characters::find_own(tx, actor, id)?;
    }
    Ok(())
}

pub(crate) fn has_shared(tx: &impl Read, user: u64, character: u64) -> Result<bool> {
    let record = Boundaries::load(tx, user)?;
    Ok(record.account.shared()
        || record
            .characters
            .get(&character)
            .is_some_and(Profile::shared))
}

/// The notification contains no disclosure or player details. It remains safe
/// even if consent changes or the quest ends before delivery succeeds.
pub(crate) fn remind_dm(tx: &mut WriteTx, dm: u64, quest: u64) -> Result<()> {
    notify(
        tx,
        dm,
        &format!("Bitte prüfe die aktuellen Spielgrenzen in Quest #{quest}: Quests → Quest → Spielgrenzen (privat)."),
        &format!("Please check the current safety boundaries for quest #{quest}: Quests → Quest → Safety boundaries (private)."),
    )
}

fn notify_changes(
    tx: &mut WriteTx,
    user: u64,
    matches: impl Fn(&Application) -> bool,
) -> Result<()> {
    for quest in tx.all::<Quest>()? {
        if active(&quest)
            && quest
                .application(user)
                .is_some_and(|a| a.selected && matches(a))
        {
            remind_dm(tx, quest.dm, quest.id)?;
        }
    }
    Ok(())
}

pub(crate) fn forget_character(tx: &mut WriteTx, user: u64, character: u64) -> Result<()> {
    let mut record = Boundaries::load(tx, user)?;
    if record.characters.remove(&character).is_some() {
        record.save(tx)?;
    }
    Ok(())
}

/// Remove production profiles when a real database is detached for testing.
pub(crate) fn forget_all_for_test(tx: &mut WriteTx) -> Result<()> {
    for profile in tx.all::<Boundaries>()? {
        tx.delete::<Boundaries>(profile.user)?;
    }
    Ok(())
}

impl Guild {
    /// An owner can read only their own record, including via the web API.
    pub fn boundary_profile(&self, actor: &Actor, character: Option<u64>) -> Result<Profile> {
        self.db.read(|tx| {
            check_owner(tx, actor, character)?;
            Ok(Boundaries::load(tx, actor.user)?.profile(character))
        })
    }

    /// Save a scope, or delete it by saving an empty profile.
    pub fn set_boundary_profile(
        &self,
        actor: &Actor,
        character: Option<u64>,
        mut profile: Profile,
    ) -> Result<()> {
        profile.validate()?;
        self.db.write(|tx| {
            check_owner(tx, actor, character)?;
            if let Some(id) = character {
                let c = characters::find_own(tx, actor, id)?;
                require(
                    c.status != CharacterStatus::Retired || profile.is_empty(),
                    "Der Charakter ist im Ruhestand.",
                    "The character is retired.",
                )?;
            }
            let mut record = Boundaries::load(tx, actor.user)?;
            let previous = record.profile(character);
            if previous == profile {
                return Ok(());
            }
            let inform = previous.shared() || profile.shared();
            match character {
                None => record.account = profile,
                Some(id) if profile.is_empty() => {
                    record.characters.remove(&id);
                }
                Some(id) => {
                    record.characters.insert(id, profile);
                }
            }
            record.save(tx)?;
            if inform {
                notify_changes(tx, actor.user, |a| {
                    character.is_none_or(|id| id == a.character)
                })?;
            }
            Ok(())
        })
    }

    /// Delete all scopes in one transaction, including any old character scope.
    pub fn delete_all_boundaries(&self, actor: &Actor) -> Result<()> {
        self.db.write(|tx| {
            check_owner(tx, actor, None)?;
            let record = Boundaries::load(tx, actor.user)?;
            tx.delete::<Boundaries>(actor.user)?;
            notify_changes(tx, actor.user, |a| {
                record.account.shared()
                    || record
                        .characters
                        .get(&a.character)
                        .is_some_and(Profile::shared)
            })?;
            Ok(())
        })
    }

    /// Authorization and the current consent are checked inside the same read
    /// as the profile. A general admin/moderator right is not consent.
    pub fn quest_boundaries(&self, actor: &Actor, id: u64) -> Result<Vec<Shared>> {
        self.db.read(|tx| {
            let quest: Option<Quest> = tx.find(id)?;
            let quest = quest.filter(|q| active(q) && q.dm == actor.user && actor.user != 0);
            let Some(quest) = quest else {
                return Err(crate::guild::refusal(
                    "Nur der zuständige DM einer offenen oder laufenden Quest darf freigegebene Spielgrenzen sehen.",
                    "Only the responsible DM of an open or running quest may read shared safety boundaries.",
                ));
            };
            let mut result = Vec::new();
            for a in quest.applications.iter().filter(|a| a.selected) {
                let record = Boundaries::load(tx, a.user)?;
                let specific = record.characters.get(&a.character).filter(|p| p.shared()).cloned();
                let account = record.account.shared().then_some(record.account);
                if account.is_some() || specific.is_some() {
                    let c = characters::find(tx, a.character)?;
                    // Defense in depth: never reveal a profile under a foreign character.
                    if c.owner != a.user {
                        continue;
                    }
                    result.push(Shared {
                        user: a.user,
                        character: c.name,
                        account,
                        specific,
                    });
                }
            }
            Ok(result)
        })
    }
}
