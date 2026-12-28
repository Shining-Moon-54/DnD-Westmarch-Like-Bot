//! Characters: registration, human review, XP and player-initiated level-ups.
use crate::{
    auctions,
    beyond::{Contents, Entry, EntryKind},
    crafting,
    economy::Goods,
    guild::{
        account, book, notify, refusal, require, require_feature, require_right, text, Actor,
        Booking, Guild, Reason,
    },
    quests,
    settings::{load, Feature, Right, Settings, MAX_CHARACTERS},
    store::{Read, Record, WriteTx},
    trade,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CharacterStatus {
    /// Waiting for a moderator.
    Pending,
    /// A moderator asked for changes.
    NeedsChanges,
    Approved,
    Rejected,
    /// Retired by the player. Kept because the history refers to it.
    Retired,
}

/// Old versions kept for a comparison.
const MAX_OLD_VERSIONS: usize = 5;

/// A level-up the player has started but not yet carried out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelUp {
    pub target: u8,
    /// Fixed at the start, so later changes of the settings do not surprise.
    pub cost: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Character {
    pub id: u64,
    pub owner: u64,
    pub name: String,
    /// Free text, e.g. `Fighter 3 / Rogue 2`.
    pub classes: String,
    /// Confirmed total level. XP alone never changes it.
    pub level: u8,
    pub status: CharacterStatus,
    /// Number of the character on D&D Beyond.
    #[serde(default)]
    pub beyond_id: Option<u64>,
    /// Explanation of the moderator for the last decision.
    #[serde(default)]
    pub review_note: String,
    #[serde(default)]
    pub reviewed_by: Option<u64>,
    /// Counts the changes by the player, see `review_character`.
    #[serde(default)]
    pub revision: u32,
    #[serde(default)]
    pub xp: u64,
    #[serde(default)]
    pub level_up: Option<LevelUp>,
    /// NOTE: Changed only by `economy::move_goods`.
    #[serde(default, skip_serializing_if = "Goods::is_empty")]
    pub goods: Goods,
}

impl Record for Character {
    const KIND: &'static str = "character";
    fn id(&self) -> u64 {
        self.id
    }
}

/// What a player enters, or what was read from D&D Beyond.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub name: String,
    pub classes: String,
    pub level: u8,
    pub beyond_id: Option<u64>,
    /// Only known for characters from D&D Beyond.
    pub contents: Option<Vec<Entry>>,
}

impl Sheet {
    fn checked(self, settings: &Settings) -> Result<Self> {
        if !(1..=settings.max_level).contains(&self.level) {
            return Err(refusal(
                format!(
                    "Das Level muss zwischen 1 und {} liegen.",
                    settings.max_level
                ),
                format!("The level must be between 1 and {}.", settings.max_level),
            ));
        }
        Ok(Self {
            name: text(&self.name, 80, "Name", "Name")?,
            classes: text(&self.classes, 100, "Klassen", "Classes")?,
            ..self
        })
    }
}

/// A character as it was submitted once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub revision: u32,
    pub name: String,
    pub classes: String,
    pub level: u8,
    pub beyond_id: Option<u64>,
    pub entries: Vec<Entry>,
}

impl Version {
    fn load(tx: &impl Read, character: &Character) -> Result<Self> {
        let contents: Option<Contents> = tx.find(character.id)?;
        Ok(Self {
            revision: character.revision,
            name: character.name.clone(),
            classes: character.classes.clone(),
            level: character.level,
            beyond_id: character.beyond_id,
            entries: contents.map(|c| c.entries).unwrap_or_default(),
        })
    }

    fn from_sheet(sheet: Sheet, revision: u32) -> Self {
        Self {
            revision,
            // As `Sheet::checked` stores them.
            name: sheet.name.trim().into(),
            classes: sheet.classes.trim().into(),
            level: sheet.level,
            beyond_id: sheet.beyond_id,
            entries: sheet.contents.unwrap_or_default(),
        }
    }

    /// Entries that `other` does not have.
    pub fn entries_missing_in<'a>(&'a self, other: &'a Self) -> impl Iterator<Item = &'a Entry> {
        let missing = |entry: &&Entry| !other.entries.contains(entry);
        self.entries.iter().filter(missing)
    }

    fn is_same_sheet(&self, other: &Self) -> bool {
        let revision = self.revision;
        *self
            == Self {
                revision,
                ..other.clone()
            }
    }
}

/// Versions the player has replaced before the decision, oldest first. A
/// moderator may still have one of them open.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct OldVersions {
    character: u64,
    versions: Vec<Version>,
}

impl Record for OldVersions {
    const KIND: &'static str = "character-versions";
    fn id(&self) -> u64 {
        self.character
    }
}

impl OldVersions {
    fn load(tx: &impl Read, character: u64) -> Result<Self> {
        Ok(tx.find(character)?.unwrap_or(Self {
            character,
            versions: Vec::new(),
        }))
    }
}

/// What `Guild::review_character` has done.
#[derive(Clone, Debug)]
pub enum Review {
    Decided(Character),
    /// Nothing yet: the player has changed the character since the moderator
    /// looked at it. Approving with the revision of `now` accepts that.
    Changed {
        /// `None` if the version is too old to compare.
        seen: Option<Version>,
        now: Version,
    },
}

/// Decision of a moderator. NOTE: Characters are never rejected automatically.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Approve,
    RequestChanges,
    Reject,
}

/// Result of a level-up check the player asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelCheck {
    Possible(LevelUp),
    Missing { missing: u64, cost: u64 },
}

pub(crate) fn find(tx: &impl Read, id: u64) -> Result<Character> {
    tx.find(id)?.ok_or_else(|| {
        refusal(
            "Diesen Charakter gibt es nicht.",
            "This character does not exist.",
        )
    })
}

/// NOTE: The same answer for foreign and for missing characters. Otherwise
/// anyone could find out which characters exist.
pub(crate) fn find_own(tx: &impl Read, actor: &Actor, id: u64) -> Result<Character> {
    tx.find(id)?
        .filter(|c: &Character| c.owner == actor.user)
        .ok_or_else(|| {
            refusal(
                "Du hast keinen solchen Charakter.",
                "You have no such character.",
            )
        })
}

fn require_approved(character: &Character) -> Result<()> {
    require(
        character.status == CharacterStatus::Approved,
        "Der Charakter ist nicht freigegeben.",
        "The character is not approved.",
    )
}

fn check_level_up(settings: &Settings, character: &Character) -> Result<LevelCheck> {
    require_approved(character)?;
    if character.level >= settings.max_level {
        return Err(refusal(
            "Das Höchstlevel ist erreicht.",
            "The maximum level has been reached.",
        ));
    }
    let cost = settings.level_cost(character.level).ok_or_else(|| {
        refusal(
            "Die Levelkosten sind noch nicht eingestellt.",
            "The level costs are not configured yet.",
        )
    })?;
    Ok(if character.xp < cost {
        LevelCheck::Missing {
            missing: cost - character.xp,
            cost,
        }
    } else {
        LevelCheck::Possible(LevelUp {
            target: character.level + 1,
            cost,
        })
    })
}

fn save_contents(tx: &mut WriteTx, character: u64, entries: Option<Vec<Entry>>) -> Result<()> {
    match entries {
        Some(entries) => tx.save(&Contents { character, entries }),
        None => tx.delete::<Contents>(character),
    }
}

/// Each area knows what still binds one of its characters.
fn require_nothing_open(tx: &impl Read, id: u64) -> Result<()> {
    let open = [
        (
            auctions::binds(tx, id)?,
            "Auktion oder Gebot",
            "auction or bid",
        ),
        (trade::binds(tx, id)?, "Handelsangebot", "trade offer"),
        (crafting::binds(tx, id)?, "Herstellung", "crafting"),
        (quests::binds(tx, id)?, "laufende Quest", "running quest"),
    ];
    let open: Vec<_> = open.into_iter().filter(|(binds, ..)| *binds).collect();
    if open.is_empty() {
        return Ok(());
    }
    let list = |names: Vec<&str>| names.join(", ");
    let de = list(open.iter().map(|(_, de, _)| *de).collect());
    let en = list(open.iter().map(|(_, _, en)| *en).collect());
    Err(refusal(
        format!("Dieser Charakter kann noch nicht in den Ruhestand. Noch offen: {de}."),
        format!("This character cannot retire yet. Still open: {en}."),
    ))
}

/// Start of every change by a player.
fn change_own<T>(
    guild: &Guild,
    actor: &Actor,
    id: u64,
    change: impl FnOnce(&mut WriteTx, &Settings, &mut Character) -> Result<T>,
) -> Result<T> {
    guild.db.write(|tx| {
        let settings = load(tx)?;
        require_feature(&settings, Feature::Characters)?;
        let mut character = find_own(tx, actor, id)?;
        let result = change(tx, &settings, &mut character)?;
        tx.save(&character)?;
        // Level or status may have changed.
        quests::recheck_open_quests(tx)?;
        Ok(result)
    })
}

/// Accounts are corrected on the page of a character, so both rights show it.
fn sees_all(actor: &Actor, settings: &Settings) -> bool {
    actor.may(settings, Right::ReviewCharacters) || actor.may(settings, Right::CorrectAccounts)
}

impl Guild {
    /// All characters of a person except retired ones.
    pub fn own_characters(&self, actor: &Actor) -> Result<Vec<Character>> {
        let mut characters: Vec<Character> = self.db.read(Read::all)?;
        characters.retain(|c| c.owner == actor.user && c.status != CharacterStatus::Retired);
        Ok(characters)
    }

    pub fn own_character(&self, actor: &Actor, id: u64) -> Result<Character> {
        self.db.read(|tx| find_own(tx, actor, id))
    }

    /// All characters, for moderators.
    pub fn all_characters(&self, actor: &Actor) -> Result<Vec<Character>> {
        self.db.read(|tx| {
            let settings = load(tx)?;
            if !sees_all(actor, &settings) {
                require_right(actor, &settings, Right::ReviewCharacters)?;
            }
            tx.all()
        })
    }

    pub fn create_character(&self, actor: &Actor, sheet: Sheet) -> Result<Character> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Characters)?;
            let sheet = sheet.checked(&settings)?;
            let account = account(tx, actor.user)?;
            let existing: Vec<Character> = tx.all()?;
            let active = existing
                .iter()
                .filter(|c| c.owner == actor.user && c.status != CharacterStatus::Retired);
            // Places beyond the setting come from the shop.
            let limit = settings.character_slots.map_or(MAX_CHARACTERS, |base| {
                let bought = u32::try_from(account.goods.slots).unwrap_or(u32::MAX);
                base.saturating_add(bought).min(MAX_CHARACTERS)
            });
            require(
                active.count() < limit as usize,
                "Du hast bereits die Höchstzahl an Charakteren.",
                "You already have the maximum number of characters.",
            )?;
            let character = Character {
                id: tx.next_id::<Character>()?,
                owner: actor.user,
                name: sheet.name,
                classes: sheet.classes,
                level: sheet.level,
                status: CharacterStatus::Pending,
                beyond_id: sheet.beyond_id,
                review_note: String::new(),
                reviewed_by: None,
                revision: 0,
                xp: 0,
                level_up: None,
                goods: Goods::default(),
            };
            tx.save(&character)?;
            save_contents(tx, character.id, sheet.contents)?;
            Ok(character)
        })
    }

    /// Correct a character before it is approved, and submit it again.
    pub fn edit_character(&self, actor: &Actor, id: u64, sheet: Sheet) -> Result<Character> {
        change_own(self, actor, id, |tx, settings, character| {
            require(
                matches!(
                    character.status,
                    CharacterStatus::Pending | CharacterStatus::NeedsChanges
                ),
                "Freigegebene Charaktere lassen sich nicht mehr bearbeiten.",
                "Approved characters can no longer be edited.",
            )?;
            let sheet = sheet.checked(settings)?;
            let mut old = OldVersions::load(tx, id)?;
            old.versions.push(Version::load(tx, character)?);
            let surplus = old.versions.len().saturating_sub(MAX_OLD_VERSIONS);
            old.versions.drain(..surplus);
            tx.save(&old)?;
            character.name = sheet.name;
            character.classes = sheet.classes;
            character.level = sheet.level;
            character.beyond_id = sheet.beyond_id;
            character.status = CharacterStatus::Pending;
            character.revision += 1;
            save_contents(tx, id, sheet.contents)?;
            Ok(character.clone())
        })
    }

    /// NOTE: Refused while something is still open. Otherwise goods and rewards
    /// would arrive at a character that nobody can use anymore.
    pub fn retire_character(&self, actor: &Actor, id: u64) -> Result<()> {
        change_own(self, actor, id, |tx, _, character| {
            require_nothing_open(tx, id)?;
            crate::boundaries::forget_character(tx, character.owner, id)?;
            character.status = CharacterStatus::Retired;
            character.level_up = None;
            Ok(())
        })
    }

    /// Characters waiting for a decision, oldest first.
    pub fn review_queue(&self, actor: &Actor) -> Result<Vec<Character>> {
        let mut characters = self.all_characters(actor)?;
        characters.retain(|c| c.status == CharacterStatus::Pending);
        Ok(characters)
    }

    /// Imported contents for the report, for moderators and the owner.
    pub fn contents(&self, actor: &Actor, id: u64) -> Result<Vec<Entry>> {
        self.db.read(|tx| {
            if !sees_all(actor, &load(tx)?) {
                find_own(tx, actor, id)?;
            }
            Ok(tx
                .find(id)?
                .map(|c: Contents| c.entries)
                .unwrap_or_default())
        })
    }

    /// Compare what the player has submitted with the sheet as it is now on
    /// D&D Beyond. `None` means that nothing has changed.
    pub fn compare_sheet(
        &self,
        actor: &Actor,
        id: u64,
        revision: u32,
        sheet: Sheet,
    ) -> Result<Option<(Version, Version)>> {
        self.db.read(|tx| {
            require_right(actor, &load(tx)?, Right::ReviewCharacters)?;
            let character = find(tx, id)?;
            let mut old = OldVersions::load(tx, id)?.versions.into_iter();
            let submitted = match old.find(|version| version.revision == revision) {
                Some(version) => version,
                None => Version::load(tx, &character)?,
            };
            let mut now = Version::from_sheet(sheet, character.revision);
            // Characters from before 0.1.0-alpha.4 were stored without features.
            let is_feature = |entry: &Entry| entry.kind == EntryKind::Feature;
            if !submitted.entries.iter().any(is_feature) {
                now.entries.retain(|entry| !is_feature(entry));
            }
            Ok((!submitted.is_same_sheet(&now)).then_some((submitted, now)))
        })
    }

    /// Decide on a character.
    ///
    /// NOTE: `revision` is the one the moderator has looked at. If the player
    /// has changed something since then, approving first only reports it. This
    /// is a hint, not a lock: the moderator can approve anyway.
    pub fn review_character(
        &self,
        actor: &Actor,
        id: u64,
        revision: u32,
        decision: Decision,
        note: &str,
    ) -> Result<Review> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Characters)?;
            require_right(actor, &settings, Right::ReviewCharacters)?;
            let mut character = find(tx, id)?;
            // Two moderators may have the same review open.
            require(
                character.status == CharacterStatus::Pending,
                "Über diesen Charakter wurde bereits entschieden.",
                "This character has already been decided on.",
            )?;
            if decision == Decision::Approve && character.revision != revision {
                let mut old = OldVersions::load(tx, id)?.versions.into_iter();
                let seen = old.find(|version| version.revision == revision);
                let now = Version::load(tx, &character)?;
                // Submitting the same again is no change.
                if !seen.as_ref().is_some_and(|seen| seen.is_same_sheet(&now)) {
                    return Ok(Review::Changed { seen, now });
                }
            }
            if decision != Decision::RequestChanges {
                tx.delete::<OldVersions>(id)?;
            }
            character.review_note = if decision == Decision::Approve {
                String::new()
            } else {
                text(note, 500, "Begründung", "Reason")?
            };
            let (status, de, en) = match decision {
                Decision::Approve => (
                    CharacterStatus::Approved,
                    "wurde freigegeben",
                    "was approved",
                ),
                Decision::RequestChanges => (
                    CharacterStatus::NeedsChanges,
                    "braucht noch Änderungen",
                    "needs changes",
                ),
                Decision::Reject => (CharacterStatus::Rejected, "wurde abgelehnt", "was rejected"),
            };
            character.status = status;
            character.reviewed_by = Some(actor.user);
            tx.save(&character)?;
            let (name, note) = (&character.name, &character.review_note);
            let reason = if note.is_empty() {
                String::new()
            } else {
                format!("\n> {note}")
            };
            notify(
                tx,
                character.owner,
                &format!("**{name}** {de}.{reason}"),
                &format!("**{name}** {en}.{reason}"),
            )?;
            Ok(Review::Decided(character))
        })
    }

    /// Correct XP by hand, with a reason that stays in the history.
    pub fn correct_xp(&self, actor: &Actor, id: u64, amount: i64, note: &str) -> Result<Character> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Characters)?;
            require_right(actor, &settings, Right::ReviewCharacters)?;
            let note = text(note, 200, "Begründung", "Reason")?;
            require(
                amount != 0 && amount.unsigned_abs() <= 1_000_000,
                "Der Betrag ist ungültig.",
                "The amount is invalid.",
            )?;
            let mut character = find(tx, id)?;
            let booking = Booking {
                user: character.owner,
                character: Some(id),
                amount,
                reason: Reason::Correction,
                by: actor.user,
                quest: None,
                note: &note,
            };
            // NOTE: No level-up check and no message here. Players look at
            // their progress when they want to.
            book(tx, &mut character.xp, &booking)?;
            tx.save(&character)?;
            Ok(character)
        })
    }

    /// Give DM XP of the account to one of the own characters.
    pub fn transfer_dm_xp(&self, actor: &Actor, id: u64, amount: u64) -> Result<Character> {
        change_own(self, actor, id, |tx, settings, character| {
            require(
                settings.dm_xp_transfer,
                "Das Übertragen von DM-XP ist nicht erlaubt.",
                "Transferring DM XP is not allowed.",
            )?;
            require_approved(character)?;
            let signed = i64::try_from(amount)
                .ok()
                .filter(|a| *a > 0)
                .ok_or_else(|| refusal("Der Betrag ist ungültig.", "The amount is invalid."))?;
            let booking = |character, amount| Booking {
                user: actor.user,
                character,
                amount,
                reason: Reason::DmTransfer,
                by: actor.user,
                quest: None,
                note: "",
            };
            let mut account = account(tx, actor.user)?;
            book(tx, &mut account.dm_xp, &booking(None, -signed))?;
            tx.save(&account)?;
            book(tx, &mut character.xp, &booking(Some(id), signed))?;
            Ok(character.clone())
        })
    }

    /// Check a level-up. Runs only when the player asks; changes nothing.
    pub fn check_level_up(&self, actor: &Actor, id: u64) -> Result<LevelCheck> {
        self.db.read(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Characters)?;
            check_level_up(&settings, &find_own(tx, actor, id)?)
        })
    }

    /// Start a level-up. The level changes only with `finish_level_up`.
    pub fn start_level_up(&self, actor: &Actor, id: u64) -> Result<LevelUp> {
        change_own(self, actor, id, |_, settings, character| {
            if let Some(open) = character.level_up {
                return Ok(open);
            }
            match check_level_up(settings, character)? {
                LevelCheck::Possible(level_up) => {
                    character.level_up = Some(level_up);
                    Ok(level_up)
                }
                LevelCheck::Missing { missing, .. } => Err(refusal(
                    format!("Es fehlen noch {missing} XP."),
                    format!("{missing} XP are still missing."),
                )),
            }
        })
    }

    pub fn cancel_level_up(&self, actor: &Actor, id: u64) -> Result<()> {
        change_own(self, actor, id, |_, _, character| {
            character.level_up = None;
            Ok(())
        })
    }

    /// Finish a level-up after the player changed the sheet on D&D Beyond.
    /// `sheet` is the current sheet for characters linked to D&D Beyond.
    ///
    /// NOTE: Level and cost are saved together, and the open request is
    /// removed. A repeated click therefore cannot charge twice.
    pub fn finish_level_up(
        &self,
        actor: &Actor,
        id: u64,
        sheet: Option<Sheet>,
    ) -> Result<Character> {
        change_own(self, actor, id, |tx, _, character| {
            require_approved(character)?;
            let open = character.level_up.take().ok_or_else(|| {
                refusal("Es ist kein Aufstieg offen.", "There is no open level-up.")
            })?;
            // A linked character cannot be confirmed without its sheet, nor
            // with the sheet of another character.
            require(
                sheet.as_ref().and_then(|s| s.beyond_id) == character.beyond_id,
                "Bitte die aktuellen Daten dieses Charakters von D&D Beyond verwenden.",
                "Please use the current data of this character from D&D Beyond.",
            )?;
            if let Some(sheet) = sheet {
                if sheet.level != open.target {
                    return Err(refusal(
                        format!(
                            "Auf D&D Beyond ist Level {} eingetragen, erwartet wird {}.",
                            sheet.level, open.target
                        ),
                        format!(
                            "D&D Beyond shows level {}, expected {}.",
                            sheet.level, open.target
                        ),
                    ));
                }
                character.classes = text(&sheet.classes, 100, "Klassen", "Classes")?;
                save_contents(tx, id, sheet.contents)?;
            }
            let booking = Booking {
                user: actor.user,
                character: Some(id),
                amount: -i64::try_from(open.cost)?,
                reason: Reason::LevelUp,
                by: actor.user,
                quest: None,
                note: "",
            };
            book(tx, &mut character.xp, &booking)?;
            character.level = open.target;
            Ok(character.clone())
        })
    }
}
