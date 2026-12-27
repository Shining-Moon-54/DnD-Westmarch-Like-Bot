//! Shortly before a session, the DM receives the links to all characters.
//!
//! The bot compares every linked character with its level here and with the
//! blocked contents. Only what is wrong is mentioned, to the DM and to the
//! moderators. It never stops a quest.
use crate::{
    beyond::Verdict,
    characters::{self, Character, Sheet},
    config::Language,
    guild::{enqueue, Guild, Pending, Task, Time},
    quests::{Quest, QuestStatus},
    settings::{load, Feature, Settings},
    store::{Read, WriteTx},
};
use anyhow::Result;
use std::collections::BTreeSet;

/// How long before the start. Players can still correct something then.
const LEAD: Time = 3600;
/// Discord allows 2000 characters per message.
const MAX_MESSAGE: usize = 1900;

/// Which of the chosen characters the DM does not know yet.
fn missing(quest: &Quest, now: Time) -> Vec<u64> {
    let is_soon = match quest.status {
        QuestStatus::Open => quest.info.start - LEAD <= now,
        // Started early or just now. Quests that have been running for longer,
        // for example since before an update, need no links anymore.
        QuestStatus::Running => now <= quest.info.start + LEAD,
        _ => false,
    };
    let chosen = quest.applications.iter().filter(|a| is_soon && a.selected);
    let new = chosen.filter(|a| !quest.briefed.contains(&a.character));
    new.map(|a| a.character).collect()
}

/// A character with its current sheet; `None` if it could not be loaded.
pub struct Checked {
    pub character: Character,
    pub sheet: Option<Sheet>,
}

impl Checked {
    /// Everything that breaks a rule the bot knows, one line each.
    fn problems(&self, settings: &Settings) -> Vec<String> {
        let Some(sheet) = &self.sheet else {
            return Vec::new();
        };
        let language = settings.language;
        let mut problems = Vec::new();
        let (there, here) = (sheet.level, self.character.level);
        if there != here {
            problems.push(match language {
                Language::De => {
                    format!("⚠️ Level {there} auf D&D Beyond, vorgesehen ist Level {here}")
                }
                Language::En => {
                    format!("⚠️ Level {there} on D&D Beyond, expected is level {here}")
                }
            });
        }
        let forbidden = language.text("nicht erlaubt", "not allowed");
        for entry in sheet.contents.iter().flatten() {
            if entry.verdict(settings) == Verdict::Blocked {
                let kind = entry.kind.name(language);
                problems.push(format!("⛔ {kind}: {} · {forbidden}", entry.name));
            }
        }
        problems
    }

    fn headline(&self, language: Language) -> String {
        let Character { name, owner, .. } = &self.character;
        let link = match self.character.beyond_id {
            Some(id) => format!("<https://www.dndbeyond.com/characters/{id}>"),
            None => language
                .text("von Hand angelegt, ohne Link", "created by hand, no link")
                .into(),
        };
        format!("• **{name}** (<@{owner}>): {link}")
    }

    /// The DM cannot open such a link either.
    fn is_unreadable(&self) -> bool {
        self.character.beyond_id.is_some() && self.sheet.is_none()
    }
}

/// Queue lines as few messages as possible.
fn send_lines(tx: &mut WriteTx, lines: &[String], task: impl Fn(String) -> Task) -> Result<()> {
    let mut message = String::new();
    for line in lines {
        if message.chars().count() + line.chars().count() >= MAX_MESSAGE {
            enqueue(tx, task(std::mem::take(&mut message)))?;
        }
        if !message.is_empty() {
            message.push('\n');
        }
        message.push_str(line);
    }
    enqueue(tx, task(message))
}

/// Tell the moderators in their channel, or else those who have approved the
/// characters: the bot does not know who else has the role.
fn tell_moderators(
    tx: &mut WriteTx,
    settings: &Settings,
    dm: u64,
    lines: &[String],
    concerned: &[&Checked],
) -> Result<()> {
    if let Some(channel) = settings.moderator_channel {
        return send_lines(tx, lines, |text| Task::Post { channel, text });
    }
    let reviewers = concerned.iter().filter_map(|c| c.character.reviewed_by);
    let reviewers: BTreeSet<u64> = reviewers.filter(|user| *user != dm).collect();
    for user in reviewers {
        send_lines(tx, lines, |text| Task::Notify { user, text })?;
    }
    Ok(())
}

impl Guild {
    /// Queue a briefing for every quest that begins soon. Called regularly.
    pub(crate) fn queue_briefings(&self, now: Time) -> Result<()> {
        if !self.settings().features.contains(&Feature::Quests) {
            return Ok(());
        }
        // Usually nothing is due, so avoid the slower write transaction.
        let quests: Vec<Quest> = self.db.read(Read::all)?;
        if quests.iter().all(|quest| missing(quest, now).is_empty()) {
            return Ok(());
        }
        self.db.write(|tx| {
            for mut quest in tx.all::<Quest>()? {
                let characters = missing(&quest, now);
                if characters.is_empty() {
                    continue;
                }
                quest.briefed.extend(&characters);
                tx.save(&quest)?;
                let quest = quest.id;
                enqueue(tx, Task::Brief { quest, characters })?;
            }
            Ok(())
        })
    }

    /// The characters of a briefing that are still taking part.
    pub fn briefing(&self, quest: u64, characters: &[u64]) -> Result<Vec<Character>> {
        self.db.read(|tx| {
            // Ended quests are stored elsewhere and need no briefing anymore.
            let Some(quest) = tx.find::<Quest>(quest)? else {
                return Ok(Vec::new());
            };
            let chosen = quest.applications.iter().filter(|a| a.selected);
            let wanted = chosen.filter(|a| characters.contains(&a.character));
            wanted.map(|a| characters::find(tx, a.character)).collect()
        })
    }

    /// Queue the messages and remove the task.
    pub fn finish_briefing(&self, task: u64, quest: u64, checked: &[Checked]) -> Result<()> {
        self.db.write(|tx| {
            tx.delete::<Pending>(task)?;
            let Some(quest) = tx.find::<Quest>(quest)? else {
                return Ok(());
            };
            if checked.is_empty() {
                return Ok(());
            }
            let settings = load(tx)?;
            let language = settings.language;
            let (title, start) = (&quest.info.title, quest.info.start);
            let mut for_dm = vec![language
                .text(
                    "**Charaktere für „{title}“** (Beginn <t:{start}:f>)",
                    "**Characters for \"{title}\"** (start <t:{start}:f>)",
                )
                .replace("{start}", &start.to_string())
                .replace("{title}", title)];
            let mut for_moderators = vec![language
                .text(
                    "**Auffällige Charaktere bei „{title}“** (Beginn <t:{start}:f>)",
                    "**Characters to look at in \"{title}\"** (start <t:{start}:f>)",
                )
                .replace("{start}", &start.to_string())
                .replace("{title}", title)];
            let mut concerned = Vec::new();
            for character in checked {
                let mut lines = vec![character.headline(language)];
                lines.extend(character.problems(&settings));
                if lines.len() > 1 {
                    for_moderators.extend(lines.iter().cloned());
                    concerned.push(character);
                }
                for_dm.append(&mut lines);
                if character.is_unreadable() {
                    let hint = language.text(
                        "❔ Ließ sich nicht prüfen, vermutlich steht der Charakter nicht auf „Public“.",
                        "❔ Could not be checked, the character is probably not set to \"Public\".",
                    );
                    for_dm.push(hint.into());
                }
            }
            let user = quest.dm;
            send_lines(tx, &for_dm, |text| Task::Notify { user, text })?;
            if concerned.is_empty() {
                return Ok(());
            }
            tell_moderators(tx, &settings, user, &for_moderators, &concerned)
        })
    }
}
