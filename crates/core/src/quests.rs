//! Quests: draft, publication, applications, selection, start and rewards.
//!
//! Life of a quest: `Draft` → `Open` → `Running` → `Completed`; it can be
//! `Cancelled` before completion. Ended quests are moved to the archive.
use crate::{
    boundaries, campaigns,
    characters::{self, Character, CharacterStatus},
    economy::{pay_rewards, Completion, Paid},
    guild::{
        account, book, enqueue, notify, now, refusal, require, require_feature, require_right,
        text, Actor, Booking, Guild, Reason, Refusal, Task, Time,
    },
    settings::{load, Difficulty, Feature, Right, Settings},
    store::{Read, Record, WriteTx},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Discord menus show at most 25 entries.
const MAX_PLAYERS: u32 = 25;
const MAX_MINUTES: u32 = 48 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestStatus {
    /// Visible only to the DM and moderators.
    Draft,
    Open,
    Running,
    Completed,
    Cancelled,
}

/// Everything the DM enters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestInfo {
    pub title: String,
    pub description: String,
    pub start: Time,
    /// End of the applications; at the start time if not set.
    pub deadline: Option<Time>,
    /// Expected duration.
    pub minutes: u32,
    pub min_players: u32,
    pub max_players: u32,
    /// Both limits are inclusive. They only count while the administrator has
    /// switched on the matching check.
    pub min_level: Option<u8>,
    pub max_level: Option<u8>,
    pub difficulty: Difficulty,
    /// Content warnings everyone can read.
    #[serde(default)]
    pub warnings: String,
    /// Content warnings shown privately, only to people who ask for them.
    #[serde(default)]
    pub hidden_warnings: String,
}

impl QuestInfo {
    pub fn deadline(&self) -> Time {
        self.deadline.unwrap_or(self.start)
    }

    fn check(&mut self, settings: &Settings) -> Result<()> {
        self.title = text(&self.title, 80, "Titel", "Title")?;
        self.description = text(&self.description, 1000, "Beschreibung", "Description")?;
        for warnings in [&mut self.warnings, &mut self.hidden_warnings] {
            *warnings = warnings.trim().to_owned();
            require(
                warnings.chars().count() <= 300,
                "Inhaltswarnungen: höchstens 300 Zeichen.",
                "Content warnings: at most 300 characters.",
            )?;
        }
        require(
            (1..=MAX_MINUTES).contains(&self.minutes),
            "Die Dauer muss zwischen 1 Minute und 48 Stunden liegen.",
            "The duration must be between 1 minute and 48 hours.",
        )?;
        if self.min_players < settings.min_players {
            return Err(refusal(
                format!(
                    "Auf diesem Server braucht jede Quest mindestens {} Spieler.",
                    settings.min_players
                ),
                format!(
                    "Every quest on this server needs at least {} players.",
                    settings.min_players
                ),
            ));
        }
        require(
            (self.min_players..=MAX_PLAYERS).contains(&self.max_players),
            "Die Höchstzahl an Spielern muss zwischen der Mindestzahl und 25 liegen.",
            "The maximum number of players must be between the minimum and 25.",
        )?;
        let (min, max) = self.limits(settings);
        require(
            min.zip(max).is_none_or(|(min, max)| min <= max),
            "Das Mindestlevel ist höher als das Höchstlevel.",
            "The minimum level is higher than the maximum level.",
        )?;
        require(
            self.deadline() <= self.start,
            "Der Anmeldeschluss muss vor dem Beginn liegen.",
            "The application deadline must be before the start.",
        )
    }

    /// The level limits that currently count.
    pub fn limits(&self, settings: &Settings) -> (Option<u8>, Option<u8>) {
        (
            self.min_level.filter(|_| settings.check_min_level),
            self.max_level.filter(|_| settings.check_max_level),
        )
    }

    /// May this character take part?
    ///
    /// NOTE: The only rule for eligibility. It is applied when applying,
    /// selecting, starting, and after every change of levels or settings.
    pub fn check_character(
        &self,
        settings: &Settings,
        character: &Character,
    ) -> std::result::Result<(), Refusal> {
        let refuse = |de: String, en: String| Err(Refusal { de, en });
        let (min, max) = self.limits(settings);
        let level = character.level;
        if character.status != CharacterStatus::Approved {
            return refuse("nicht freigegeben".into(), "not approved".into());
        }
        if let Some(min) = min.filter(|min| level < *min) {
            return refuse(
                format!("Level {level}, mindestens {min} nötig"),
                format!("level {level}, at least {min} needed"),
            );
        }
        if let Some(max) = max.filter(|max| level > *max) {
            return refuse(
                format!("Level {level}, höchstens {max} erlaubt"),
                format!("level {level}, at most {max} allowed"),
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Application {
    pub user: u64,
    pub character: u64,
    /// Otherwise on the waiting list. The order of the list is its order.
    pub selected: bool,
    /// Personal boundaries, only for the DM. Deleted when the quest ends.
    #[serde(default)]
    pub note: String,
}

/// What was confirmed at the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestResult {
    pub minutes: u32,
    pub present: Vec<u64>,
    pub player_xp: u64,
    pub dm_xp: u64,
    #[serde(default)]
    pub currencies: Vec<Paid>,
}

/// The campaign a quest belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestCampaign {
    pub id: u64,
    /// Copy for showing the quest; kept up to date while it is current.
    pub title: String,
}

/// Where Discord shows a public post.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Post {
    pub channel: u64,
    pub message: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Quest {
    pub id: u64,
    pub dm: u64,
    pub status: QuestStatus,
    pub info: QuestInfo,
    #[serde(default)]
    pub applications: Vec<Application>,
    /// Whether the end of the applications was already processed.
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub result: Option<QuestResult>,
    #[serde(default)]
    pub post: Option<Post>,
    #[serde(default)]
    pub campaign: Option<QuestCampaign>,
    /// Characters the DM has received the links of.
    #[serde(default)]
    pub briefed: BTreeSet<u64>,
}

impl Record for Quest {
    const KIND: &'static str = "quest";
    fn id(&self) -> u64 {
        self.id
    }
}

/// NOTE: Ended quests are stored separately, so that checks of current quests
/// stay fast after years of play.
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
struct Archived(Quest);

impl Record for Archived {
    const KIND: &'static str = "quest-archive";
    fn id(&self) -> u64 {
        self.0.id
    }
}

/// For the copy on a test server, see `test_mode`.
pub(crate) fn forget_posts(tx: &mut WriteTx) -> Result<()> {
    for mut quest in tx.all::<Quest>()? {
        quest.post = None;
        tx.save(&quest)?;
    }
    for mut quest in tx.all::<Archived>()? {
        quest.0.post = None;
        tx.save(&quest)?;
    }
    Ok(())
}

impl Quest {
    pub fn is_managed_by(&self, actor: &Actor, settings: &Settings) -> bool {
        self.dm == actor.user || actor.may(settings, Right::ManageQuests)
    }

    pub fn application(&self, user: u64) -> Option<&Application> {
        self.applications.iter().find(|a| a.user == user)
    }

    pub fn selected(&self) -> usize {
        self.applications.iter().filter(|a| a.selected).count()
    }

    pub fn needed_players(&self, settings: &Settings) -> usize {
        self.info.min_players.max(settings.min_players) as usize
    }

    /// Fill free places in order of application.
    fn fill_places(&mut self, tx: &mut WriteTx, settings: &Settings) -> Result<()> {
        if !settings.auto_select || !self.closed {
            return Ok(());
        }
        let mut free = (self.info.max_players as usize).saturating_sub(self.selected());
        let mut shared = false;
        for application in self.applications.iter_mut().filter(|a| !a.selected) {
            if free == 0 {
                break;
            }
            application.selected = true;
            free -= 1;
            notify_selected(tx, application.user, &self.info.title)?;
            shared |= boundaries::has_shared(tx, application.user, application.character)?;
        }
        if shared {
            boundaries::remind_dm(tx, self.dm, self.id)?;
        }
        Ok(())
    }

    /// Remove applications that no longer fit, and tell the players why.
    fn drop_ineligible(&mut self, tx: &mut WriteTx, settings: &Settings) -> Result<()> {
        let mut kept = Vec::new();
        for application in std::mem::take(&mut self.applications) {
            let character = characters::find(tx, application.character)?;
            match self.info.check_character(settings, &character) {
                Ok(()) => kept.push(application),
                Err(reason) => {
                    let (name, title) = (&character.name, &self.info.title);
                    notify(
                        tx,
                        application.user,
                        &format!("Deine Anmeldung von **{name}** für „{title}“ wurde aufgehoben: {}. Du kannst einen anderen Charakter anmelden.", reason.de),
                        &format!("Your application of **{name}** for \"{title}\" was removed: {}. You can apply with another character.", reason.en),
                    )?;
                }
            }
        }
        self.applications = kept;
        self.fill_places(tx, settings)
    }

    fn save(&self, tx: &mut WriteTx) -> Result<()> {
        if matches!(self.status, QuestStatus::Completed | QuestStatus::Cancelled) {
            let mut quest = self.clone();
            for application in &mut quest.applications {
                application.note.clear();
            }
            tx.delete::<Quest>(self.id)?;
            tx.save(&Archived(quest))?;
        } else {
            tx.save(self)?;
        }
        if self.status != QuestStatus::Draft {
            enqueue(tx, Task::ShowQuest(self.id))?;
        }
        Ok(())
    }

    fn cancel(&mut self, tx: &mut WriteTx, de: &str, en: &str) -> Result<()> {
        self.status = QuestStatus::Cancelled;
        let title = &self.info.title;
        for user in self.applications.iter().map(|a| a.user).chain([self.dm]) {
            notify(
                tx,
                user,
                &format!("Die Quest „{title}“ wurde abgesagt: {de}"),
                &format!("The quest \"{title}\" was cancelled: {en}"),
            )?;
        }
        Ok(())
    }
}

fn notify_selected(tx: &mut WriteTx, user: u64, title: &str) -> Result<()> {
    notify(
        tx,
        user,
        &format!("Du bist bei der Quest „{title}“ dabei! 🎉"),
        &format!("You have a place in the quest \"{title}\"! 🎉"),
    )
}

fn notify_not_selected(tx: &mut WriteTx, user: u64, title: &str) -> Result<()> {
    notify(
        tx,
        user,
        &format!("Für die Quest „{title}“ bist du auf der Warteliste."),
        &format!("You are on the waiting list for the quest \"{title}\"."),
    )
}

fn find(tx: &impl Read, id: u64) -> Result<Quest> {
    if let Some(quest) = tx.find::<Quest>(id)? {
        return Ok(quest);
    }
    tx.find::<Archived>(id)?
        .map(|a| a.0)
        .ok_or_else(|| refusal("Diese Quest gibt es nicht.", "This quest does not exist."))
}

/// Drafts of others look like missing quests.
fn find_visible(tx: &impl Read, actor: &Actor, id: u64) -> Result<Quest> {
    let quest = find(tx, id)?;
    let visible = quest.status != QuestStatus::Draft || quest.is_managed_by(actor, &load(tx)?);
    require(
        visible,
        "Diese Quest gibt es nicht.",
        "This quest does not exist.",
    )?;
    Ok(quest)
}

fn require_status(quest: &Quest, status: QuestStatus) -> Result<()> {
    require(
        quest.status == status,
        "Das ist beim aktuellen Stand der Quest nicht möglich.",
        "This is not possible in the current state of the quest.",
    )
}

/// Check all open applications again after levels or settings have changed.
pub(crate) fn recheck_open_quests(tx: &mut WriteTx) -> Result<()> {
    let settings = load(tx)?;
    for mut quest in tx.all::<Quest>()? {
        if quest.status != QuestStatus::Open {
            continue;
        }
        let before = quest.applications.clone();
        quest.drop_ineligible(tx, &settings)?;
        if quest.applications != before {
            quest.save(tx)?;
        }
    }
    Ok(())
}

/// Whether a character is out on a quest that has begun. Applications for open
/// quests bind nobody, they simply end.
pub(crate) fn binds(tx: &impl Read, character: u64) -> Result<bool> {
    let mut quests = tx.all::<Quest>()?.into_iter();
    Ok(quests.any(|quest| {
        let mut players = quest.applications.iter().filter(|a| a.selected);
        quest.status == QuestStatus::Running && players.any(|a| a.character == character)
    }))
}

/// Common frame of all changes by the DM.
fn manage<T>(
    guild: &Guild,
    actor: &Actor,
    id: u64,
    change: impl FnOnce(&mut WriteTx, &Settings, &mut Quest) -> Result<T>,
) -> Result<T> {
    guild.db.write(|tx| {
        let settings = load(tx)?;
        require_feature(&settings, Feature::Quests)?;
        let mut quest = find_visible(tx, actor, id)?;
        require(
            quest.is_managed_by(actor, &settings),
            "Das darf nur der DM dieser Quest.",
            "Only the DM of this quest can do this.",
        )?;
        let result = change(tx, &settings, &mut quest)?;
        quest.save(tx)?;
        Ok(result)
    })
}

impl Guild {
    /// Current quests the person may see, next one first.
    pub fn quests(&self, actor: &Actor) -> Result<Vec<Quest>> {
        self.db.read(|tx| {
            let settings = load(tx)?;
            let mut quests: Vec<Quest> = tx.all()?;
            quests.retain(|q| q.status != QuestStatus::Draft || q.is_managed_by(actor, &settings));
            quests.sort_by_key(|q| q.info.start);
            Ok(quests)
        })
    }

    pub fn quest(&self, actor: &Actor, id: u64) -> Result<Quest> {
        self.db.read(|tx| find_visible(tx, actor, id))
    }

    /// Applications with their characters, only for the DM.
    pub fn applicants(&self, actor: &Actor, id: u64) -> Result<Vec<(Application, Character)>> {
        self.db.read(|tx| {
            let quest = find_visible(tx, actor, id)?;
            require(
                quest.is_managed_by(actor, &load(tx)?),
                "Das darf nur der DM dieser Quest.",
                "Only the DM of this quest can do this.",
            )?;
            let applications = quest.applications.into_iter();
            applications
                .map(|application| {
                    let character = characters::find(tx, application.character)?;
                    Ok((application, character))
                })
                .collect()
        })
    }

    /// For showing the public post. Drafts have none.
    pub fn quest_for_post(&self, id: u64) -> Result<Quest> {
        self.db.read(|tx| find_visible(tx, &Actor::default(), id))
    }

    /// Remember the public post. Does not trigger another update of it.
    pub fn set_quest_post(&self, id: u64, post: Post) -> Result<()> {
        self.db.write(|tx| {
            if let Some(mut quest) = tx.find::<Quest>(id)? {
                quest.post = Some(post);
                return tx.save(&quest);
            }
            let mut quest = find(tx, id)?;
            quest.post = Some(post);
            tx.save(&Archived(quest))
        })
    }

    pub fn create_quest(&self, actor: &Actor, mut info: QuestInfo) -> Result<Quest> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Quests)?;
            require_right(actor, &settings, Right::OfferQuests)?;
            info.check(&settings)?;
            let quest = Quest {
                id: tx.next_id::<Quest>()?,
                dm: actor.user,
                status: QuestStatus::Draft,
                info,
                applications: Vec::new(),
                closed: false,
                result: None,
                post: None,
                campaign: None,
                briefed: BTreeSet::new(),
            };
            quest.save(tx)?;
            Ok(quest)
        })
    }

    /// Change a draft or an open quest. Moving the start reopens applications
    /// if the deadline moves into the future.
    pub fn edit_quest(
        &self,
        actor: &Actor,
        id: u64,
        change: impl FnOnce(&Settings, &mut QuestInfo) -> Result<()>,
    ) -> Result<Quest> {
        manage(self, actor, id, |tx, settings, quest| {
            require(
                matches!(quest.status, QuestStatus::Draft | QuestStatus::Open),
                "Begonnene oder beendete Quests lassen sich nicht ändern.",
                "Started or ended quests cannot be changed.",
            )?;
            let old_start = quest.info.start;
            change(settings, &mut quest.info)?;
            quest.info.check(settings)?;
            require(
                quest.selected() <= quest.info.max_players as usize,
                "Es sind bereits mehr Spieler ausgewählt.",
                "More players are already selected.",
            )?;
            if quest.status == QuestStatus::Open {
                require_future(&quest.info)?;
                quest.closed = quest.info.deadline() <= now();
                quest.drop_ineligible(tx, settings)?;
                if quest.info.start != old_start {
                    // The characters may change until the new date.
                    quest.briefed.clear();
                    let (title, time) = (&quest.info.title, quest.info.start);
                    for application in &quest.applications {
                        notify(
                            tx,
                            application.user,
                            &format!("Die Quest „{title}“ wurde verschoben auf <t:{time}:f>."),
                            &format!("The quest \"{title}\" was moved to <t:{time}:f>."),
                        )?;
                    }
                }
            }
            Ok(quest.clone())
        })
    }

    /// Attach a quest to a campaign, or detach it with `None`.
    pub fn set_quest_campaign(
        &self,
        actor: &Actor,
        id: u64,
        campaign: Option<u64>,
    ) -> Result<Quest> {
        manage(self, actor, id, |tx, settings, quest| {
            require_feature(settings, Feature::Campaigns)?;
            require(
                !matches!(
                    quest.status,
                    QuestStatus::Completed | QuestStatus::Cancelled
                ),
                "Beendete Quests lassen sich nicht ändern.",
                "Ended quests cannot be changed.",
            )?;
            quest.campaign = campaign.map(|id| campaigns::link(tx, id)).transpose()?;
            Ok(quest.clone())
        })
    }

    pub fn publish_quest(&self, actor: &Actor, id: u64) -> Result<Quest> {
        manage(self, actor, id, |_, settings, quest| {
            require_status(quest, QuestStatus::Draft)?;
            // The settings may have changed since the draft was written.
            quest.info.check(settings)?;
            require_future(&quest.info)?;
            // Otherwise the quest would be cancelled at once, without players.
            require(
                quest.info.deadline() > now(),
                "Der Anmeldeschluss liegt in der Vergangenheit.",
                "The application deadline is in the past.",
            )?;
            quest.status = QuestStatus::Open;
            Ok(quest.clone())
        })
    }

    /// Apply, or change the character of an existing application.
    pub fn apply(&self, actor: &Actor, id: u64, character: u64, note: &str) -> Result<Quest> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Quests)?;
            let mut quest = find_visible(tx, actor, id)?;
            require(
                quest.status == QuestStatus::Open && now() < quest.info.deadline(),
                "Die Anmeldung ist geschlossen.",
                "Applications are closed.",
            )?;
            require(
                quest.dm != actor.user,
                "Der DM kann nicht als Spieler teilnehmen.",
                "The DM cannot take part as a player.",
            )?;
            let note = note.trim().to_owned();
            require(
                note.chars().count() <= 300,
                "Der Hinweis darf höchstens 300 Zeichen lang sein.",
                "The note can have at most 300 characters.",
            )?;
            let character: Character = tx
                .find(character)?
                .filter(|c: &Character| c.owner == actor.user)
                .ok_or_else(|| {
                    refusal(
                        "Du hast keinen solchen Charakter.",
                        "You have no such character.",
                    )
                })?;
            if let Err(reason) = quest.info.check_character(&settings, &character) {
                return Err(refusal(
                    format!("{} kann nicht teilnehmen: {}.", character.name, reason.de),
                    format!("{} cannot take part: {}.", character.name, reason.en),
                ));
            }
            match quest.applications.iter_mut().find(|a| a.user == actor.user) {
                // Keeps the place in the order.
                Some(existing) => {
                    if existing.selected
                        && existing.character != character.id
                        && (boundaries::has_shared(tx, actor.user, existing.character)?
                            || boundaries::has_shared(tx, actor.user, character.id)?)
                    {
                        boundaries::remind_dm(tx, quest.dm, id)?;
                    }
                    existing.character = character.id;
                    existing.note = note;
                }
                None => quest.applications.push(Application {
                    user: actor.user,
                    character: character.id,
                    selected: false,
                    note,
                }),
            }
            quest.save(tx)?;
            Ok(quest)
        })
    }

    /// Withdraw an application, also after being selected.
    pub fn withdraw(&self, actor: &Actor, id: u64) -> Result<Quest> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Quests)?;
            let mut quest = find_visible(tx, actor, id)?;
            require_status(&quest, QuestStatus::Open)?;
            let position = quest.applications.iter().position(|a| a.user == actor.user);
            let position = position
                .ok_or_else(|| refusal("Du bist nicht angemeldet.", "You have not applied."))?;
            let removed = quest.applications.remove(position);
            if removed.selected {
                let title = &quest.info.title;
                notify(
                    tx,
                    quest.dm,
                    &format!("<@{}> hat sich von „{title}“ abgemeldet.", actor.user),
                    &format!("<@{}> withdrew from \"{title}\".", actor.user),
                )?;
            }
            quest.fill_places(tx, &settings)?;
            quest.save(tx)?;
            Ok(quest)
        })
    }

    /// Set exactly these users as participants; all others wait.
    pub fn select_players(&self, actor: &Actor, id: u64, users: &[u64]) -> Result<Quest> {
        manage(self, actor, id, |tx, settings, quest| {
            require_status(quest, QuestStatus::Open)?;
            quest.drop_ineligible(tx, settings)?;
            let users: BTreeSet<u64> = users.iter().copied().collect();
            require(
                users.len() <= quest.info.max_players as usize,
                "So viele Plätze hat die Quest nicht.",
                "The quest does not have that many places.",
            )?;
            require(
                users.iter().all(|u| quest.application(*u).is_some()),
                "Jemand aus der Auswahl ist nicht mehr angemeldet.",
                "Someone in the selection is no longer an applicant.",
            )?;
            let mut shared = false;
            for application in &mut quest.applications {
                let selected = users.contains(&application.user);
                if selected == application.selected {
                    continue;
                }
                application.selected = selected;
                shared |= boundaries::has_shared(tx, application.user, application.character)?;
                if selected {
                    notify_selected(tx, application.user, &quest.info.title)?;
                } else {
                    notify_not_selected(tx, application.user, &quest.info.title)?;
                }
            }
            if shared {
                boundaries::remind_dm(tx, quest.dm, quest.id)?;
            }
            Ok(quest.clone())
        })
    }

    pub fn start_quest(&self, actor: &Actor, id: u64) -> Result<Quest> {
        manage(self, actor, id, |tx, settings, quest| {
            require_status(quest, QuestStatus::Open)?;
            quest.drop_ineligible(tx, settings)?;
            let (selected, needed) = (quest.selected(), quest.needed_players(settings));
            if selected < needed {
                return Err(refusal(
                    format!("Es sind {selected} Spieler ausgewählt, nötig sind {needed}."),
                    format!("{selected} players are selected, {needed} are needed."),
                ));
            }
            for application in quest.applications.iter().filter(|a| !a.selected) {
                let title = &quest.info.title;
                notify(
                    tx,
                    application.user,
                    &format!(
                        "Die Quest „{title}“ hat ohne dich begonnen. Beim nächsten Mal klappt es!"
                    ),
                    &format!(
                        "The quest \"{title}\" has started without you. Better luck next time!"
                    ),
                )?;
            }
            quest.applications.retain(|a| a.selected);
            quest.status = QuestStatus::Running;
            Ok(quest.clone())
        })
    }

    /// Confirm duration and attendance, and pay the rewards.
    ///
    /// NOTE: Rewards and the new status are saved together. A quest can leave
    /// `Running` only once, so nothing is ever paid twice.
    pub fn complete_quest(
        &self,
        actor: &Actor,
        id: u64,
        minutes: u32,
        present: &[u64],
    ) -> Result<Quest> {
        manage(self, actor, id, |tx, settings, quest| {
            require_status(quest, QuestStatus::Running)?;
            require(
                (1..=MAX_MINUTES).contains(&minutes),
                "Die Dauer muss zwischen 1 Minute und 48 Stunden liegen.",
                "The duration must be between 1 minute and 48 hours.",
            )?;
            let present: BTreeSet<u64> = present.iter().copied().collect();
            require(
                !present.is_empty() && present.iter().all(|u| quest.application(*u).is_some()),
                "Bitte mindestens einen Teilnehmer dieser Quest angeben.",
                "Please choose at least one participant of this quest.",
            )?;
            let difficulty = quest.info.difficulty;
            let player_xp = settings.reward(settings.player_reward, difficulty, minutes);
            let dm_xp = settings.reward(settings.dm_reward, difficulty, minutes);
            let booking = |user, character, amount| -> Result<Booking> {
                Ok(Booking {
                    user,
                    character,
                    amount: i64::try_from(amount)?,
                    reason: Reason::QuestReward,
                    by: actor.user,
                    quest: Some(id),
                    note: "",
                })
            };
            for application in quest
                .applications
                .iter()
                .filter(|a| present.contains(&a.user))
            {
                let mut character = characters::find(tx, application.character)?;
                let booking = booking(application.user, Some(character.id), player_xp)?;
                book(tx, &mut character.xp, &booking)?;
                tx.save(&character)?;
            }
            let mut dm = account(tx, quest.dm)?;
            book(tx, &mut dm.dm_xp, &booking(quest.dm, None, dm_xp)?)?;
            tx.save(&dm)?;
            let players = quest.applications.iter();
            let players = players.filter(|a| present.contains(&a.user));
            let players: Vec<_> = players.map(|a| (a.user, a.character)).collect();
            let done = Completion {
                quest: id,
                by: actor.user,
                dm: quest.dm,
                players: &players,
                difficulty,
                minutes,
            };
            let currencies = pay_rewards(tx, settings, &done)?;
            campaigns::record_quest(tx, quest, &present)?;
            quest.status = QuestStatus::Completed;
            quest.result = Some(QuestResult {
                minutes,
                present: present.into_iter().collect(),
                player_xp,
                dm_xp,
                currencies,
            });
            Ok(quest.clone())
        })
    }

    pub fn cancel_quest(&self, actor: &Actor, id: u64) -> Result<Quest> {
        manage(self, actor, id, |tx, _, quest| {
            match quest.status {
                // Nobody has seen a draft, so nobody needs a message.
                QuestStatus::Draft => quest.status = QuestStatus::Cancelled,
                QuestStatus::Open | QuestStatus::Running => {
                    quest.cancel(tx, "vom DM abgesagt.", "cancelled by the DM.")?;
                }
                _ => require_status(quest, QuestStatus::Open)?,
            }
            Ok(quest.clone())
        })
    }

    /// Process deadlines and start times that have passed. Called regularly.
    pub fn process_due_quests(&self, now: Time) -> Result<()> {
        // After the start, only quests without enough players need attention;
        // the others wait for the DM.
        let is_due = |q: &Quest, settings: &Settings| {
            let short = q.selected() < q.needed_players(settings);
            q.status == QuestStatus::Open
                && (q.info.deadline() <= now && !q.closed || q.info.start <= now && short)
        };
        // Usually nothing is due, so avoid the slower write transaction.
        let settings = self.settings();
        if !settings.has(Feature::Quests) {
            return Ok(());
        }
        let quests: Vec<Quest> = self.db.read(Read::all)?;
        if !quests.iter().any(|q| is_due(q, &settings)) {
            return Ok(());
        }
        self.db.write(|tx| {
            let settings = load(tx)?;
            let due = tx.all::<Quest>()?.into_iter();
            for mut quest in due.filter(|q| is_due(q, &settings)) {
                let before = (quest.applications.clone(), quest.closed);
                let newly_closed = !quest.closed;
                quest.closed = true;
                quest.drop_ineligible(tx, &settings)?;
                let needed = quest.needed_players(&settings);
                // NOTE: Until the start, waiting players count as well: the DM
                // may simply not have chosen yet.
                let players = if quest.info.start <= now {
                    quest.selected()
                } else {
                    quest.applications.len()
                };
                if players < needed {
                    quest.cancel(
                        tx,
                        &format!("Es gibt {players} von mindestens {needed} Spielern."),
                        &format!("There are {players} of at least {needed} players."),
                    )?;
                } else if newly_closed && !settings.auto_select {
                    let title = &quest.info.title;
                    notify(
                        tx,
                        quest.dm,
                        &format!("Die Anmeldung für „{title}“ ist beendet. Bitte wähle die Teilnehmer aus."),
                        &format!("Applications for \"{title}\" have ended. Please choose the participants."),
                    )?;
                }
                if (quest.applications.clone(), quest.closed) != before
                    || quest.status != QuestStatus::Open
                {
                    quest.save(tx)?;
                }
            }
            Ok(())
        })
    }
}

fn require_future(info: &QuestInfo) -> Result<()> {
    require(
        info.start > now(),
        "Der Beginn liegt in der Vergangenheit.",
        "The start is in the past.",
    )
}
