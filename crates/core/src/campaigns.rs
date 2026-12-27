//! Campaigns: story arcs shared by the whole server. Any DM can continue
//! them, and quests of different DMs and players leave their mark.
use crate::{
    guild::{
        enqueue, now, refusal, require, require_feature, require_right, text, Actor, Guild, Task,
        Time,
    },
    quests::{Quest, QuestCampaign, QuestStatus},
    settings::{load, Feature, Right, Settings},
    store::{Read, Record, WriteTx},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Older versions kept per entry.
const MAX_VERSIONS: usize = 20;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Campaign {
    pub id: u64,
    pub title: String,
    pub summary: String,
    /// Ended campaigns stay readable but accept no changes.
    #[serde(default)]
    pub ended: bool,
    pub by: u64,
    /// Everyone who took part in a completed quest, as player or DM.
    #[serde(default)]
    pub members: BTreeSet<u64>,
    /// Completed quests, in order of completion.
    #[serde(default)]
    pub quests: Vec<u64>,
}

impl Record for Campaign {
    const KIND: &'static str = "campaign";
    fn id(&self) -> u64 {
        self.id
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    Chapter,
    /// Something that happened; together they form the timeline.
    Event,
    /// How things are now, e.g. who rules a town.
    World,
    Npc,
    Faction,
}

/// Who can read an entry, from everyone to the author alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Public,
    /// People who took part in a completed quest, and DMs.
    Members,
    Dms,
    /// NOTE: Not even moderators can read private notes.
    Private,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryText {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EntryVersion {
    pub text: EntryText,
    pub time: Time,
    pub by: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CampaignEntry {
    pub id: u64,
    pub campaign: u64,
    /// Decides about private entries.
    pub author: u64,
    pub kind: EntryKind,
    pub visibility: Visibility,
    pub created: Time,
    /// Increases with every change.
    pub version: u32,
    /// Oldest first; the last one is valid.
    pub versions: Vec<EntryVersion>,
}

impl Record for CampaignEntry {
    const KIND: &'static str = "campaign-entry";
    fn id(&self) -> u64 {
        self.id
    }
}

impl CampaignEntry {
    /// The valid text. There is always at least one version.
    pub fn text(&self) -> Option<&EntryText> {
        self.versions.last().map(|v| &v.text)
    }

    /// NOTE: The only rule for reading entries.
    fn is_visible(&self, campaign: &Campaign, actor: &Actor, settings: &Settings) -> bool {
        // Whoever shapes the campaign has to see what is there.
        let for_dms = actor.is_dm(settings) || actor.may(settings, Right::ShapeCampaigns);
        match self.visibility {
            Visibility::Public => true,
            Visibility::Members => campaign.members.contains(&actor.user) || for_dms,
            Visibility::Dms => for_dms,
            Visibility::Private => self.author == actor.user,
        }
    }
}

fn find(tx: &impl Read, id: u64) -> Result<Campaign> {
    tx.find(id)?.ok_or_else(|| {
        refusal(
            "Diese Kampagne gibt es nicht.",
            "This campaign does not exist.",
        )
    })
}

/// Entries of others look like missing ones.
fn find_entry(
    tx: &impl Read,
    actor: &Actor,
    settings: &Settings,
    id: u64,
) -> Result<(Campaign, CampaignEntry)> {
    let missing = || {
        refusal(
            "Diesen Eintrag gibt es nicht.",
            "This entry does not exist.",
        )
    };
    let entry: CampaignEntry = tx.find(id)?.ok_or_else(missing)?;
    let campaign = find(tx, entry.campaign)?;
    if entry.is_visible(&campaign, actor, settings) {
        Ok((campaign, entry))
    } else {
        Err(missing())
    }
}

/// Common frame of all changes by DMs.
fn manage<T>(
    guild: &Guild,
    actor: &Actor,
    change: impl FnOnce(&mut WriteTx, &Settings) -> Result<T>,
) -> Result<T> {
    guild.db.write(|tx| {
        let settings = load(tx)?;
        require_feature(&settings, Feature::Campaigns)?;
        require_right(actor, &settings, Right::ShapeCampaigns)?;
        change(tx, &settings)
    })
}

fn require_running(campaign: &Campaign) -> Result<()> {
    require(
        !campaign.ended,
        "Diese Kampagne ist beendet.",
        "This campaign has ended.",
    )
}

/// The link for a quest that should belong to a campaign.
pub(crate) fn link(tx: &impl Read, id: u64) -> Result<QuestCampaign> {
    let campaign = find(tx, id)?;
    require_running(&campaign)?;
    Ok(QuestCampaign {
        id,
        title: campaign.title,
    })
}

/// Remember a completed quest and the people who were there.
pub(crate) fn record_quest(tx: &mut WriteTx, quest: &Quest, present: &BTreeSet<u64>) -> Result<()> {
    if let Some(link) = &quest.campaign {
        let mut campaign = find(tx, link.id)?;
        campaign.members.extend(present);
        campaign.members.insert(quest.dm);
        campaign.quests.push(quest.id);
        tx.save(&campaign)?;
    }
    Ok(())
}

/// Quests carry a copy of the title, so that showing them stays fast.
fn update_quest_titles(tx: &mut WriteTx, campaign: &Campaign) -> Result<()> {
    for mut quest in tx.all::<Quest>()? {
        let Some(link) = quest.campaign.as_mut().filter(|c| c.id == campaign.id) else {
            continue;
        };
        link.title.clone_from(&campaign.title);
        tx.save(&quest)?;
        if quest.status != QuestStatus::Draft {
            enqueue(tx, Task::ShowQuest(quest.id))?;
        }
    }
    Ok(())
}

impl Guild {
    /// Running campaigns first, newest first.
    pub fn campaigns(&self) -> Result<Vec<Campaign>> {
        let mut campaigns: Vec<Campaign> = self.db.read(Read::all)?;
        campaigns.sort_by_key(|c| (c.ended, std::cmp::Reverse(c.id)));
        Ok(campaigns)
    }

    pub fn campaign(&self, id: u64) -> Result<Campaign> {
        self.db.read(|tx| find(tx, id))
    }

    /// Create a campaign, or change title and summary of an existing one.
    pub fn save_campaign(
        &self,
        actor: &Actor,
        existing: Option<u64>,
        title: &str,
        summary: &str,
    ) -> Result<Campaign> {
        manage(self, actor, |tx, _| {
            let title = text(title, 80, "Titel", "Title")?;
            let summary = text(summary, 1000, "Beschreibung", "Description")?;
            let campaign = match existing {
                Some(id) => {
                    let campaign = find(tx, id)?;
                    require_running(&campaign)?;
                    Campaign {
                        title,
                        summary,
                        ..campaign
                    }
                }
                None => Campaign {
                    id: tx.next_id::<Campaign>()?,
                    title,
                    summary,
                    ended: false,
                    by: actor.user,
                    members: BTreeSet::new(),
                    quests: Vec::new(),
                },
            };
            tx.save(&campaign)?;
            update_quest_titles(tx, &campaign)?;
            Ok(campaign)
        })
    }

    /// End a campaign, or continue an ended one.
    pub fn end_campaign(&self, actor: &Actor, id: u64, ended: bool) -> Result<Campaign> {
        manage(self, actor, |tx, _| {
            let mut campaign = find(tx, id)?;
            campaign.ended = ended;
            tx.save(&campaign)?;
            Ok(campaign)
        })
    }

    /// Entries of a campaign this person can read, oldest first.
    pub fn campaign_entries(&self, actor: &Actor, campaign: u64) -> Result<Vec<CampaignEntry>> {
        self.db.read(|tx| {
            let (settings, campaign) = (load(tx)?, find(tx, campaign)?);
            let mut entries: Vec<CampaignEntry> = tx.all()?;
            entries
                .retain(|e| e.campaign == campaign.id && e.is_visible(&campaign, actor, &settings));
            Ok(entries)
        })
    }

    pub fn campaign_entry(&self, actor: &Actor, id: u64) -> Result<CampaignEntry> {
        self.db
            .read(|tx| Ok(find_entry(tx, actor, &load(tx)?, id)?.1))
    }

    pub fn add_campaign_entry(
        &self,
        actor: &Actor,
        campaign: u64,
        kind: EntryKind,
        visibility: Visibility,
        text: &EntryText,
    ) -> Result<CampaignEntry> {
        manage(self, actor, |tx, _| {
            require_running(&find(tx, campaign)?)?;
            let first = version(actor, text)?;
            let entry = CampaignEntry {
                id: tx.next_id::<CampaignEntry>()?,
                campaign,
                author: actor.user,
                kind,
                visibility,
                created: first.time,
                version: 1,
                versions: vec![first],
            };
            tx.save(&entry)?;
            Ok(entry)
        })
    }

    /// Change an entry.
    ///
    /// NOTE: `seen` is the version the DM was looking at. If another DM
    /// changed the entry meanwhile, nothing is overwritten.
    pub fn change_campaign_entry(
        &self,
        actor: &Actor,
        id: u64,
        seen: u32,
        visibility: Visibility,
        text: &EntryText,
    ) -> Result<CampaignEntry> {
        manage(self, actor, |tx, settings| {
            let (campaign, mut entry) = find_entry(tx, actor, settings, id)?;
            require_running(&campaign)?;
            require(
                entry.version == seen,
                "Jemand hat den Eintrag inzwischen geändert. Bitte noch einmal öffnen.",
                "Someone has changed this entry meanwhile. Please open it again.",
            )?;
            require(
                visibility != Visibility::Private || entry.author == actor.user,
                "Nur eigene Einträge lassen sich privat stellen.",
                "Only your own entries can be made private.",
            )?;
            entry.versions.push(version(actor, text)?);
            let surplus = entry.versions.len().saturating_sub(MAX_VERSIONS);
            entry.versions.drain(..surplus);
            entry.version += 1;
            entry.visibility = visibility;
            tx.save(&entry)?;
            Ok(entry)
        })
    }
}

fn version(actor: &Actor, entry: &EntryText) -> Result<EntryVersion> {
    Ok(EntryVersion {
        text: EntryText {
            title: text(&entry.title, 80, "Titel", "Title")?,
            body: text(&entry.body, 1500, "Text", "Text")?,
        },
        time: now(),
        by: actor.user,
    })
}
