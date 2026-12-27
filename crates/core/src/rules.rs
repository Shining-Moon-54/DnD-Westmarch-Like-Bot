//! Server rules with drafts, explicit publication and version history.
use crate::{
    guild::{
        enqueue, now, refusal, require, require_feature, require_right, text, Actor, Guild, Task,
        Time,
    },
    quests::Post,
    settings::{load, Feature, Right},
    store::{Read, Record, WriteTx},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Fits into one Discord message together with title and footer.
const MAX_BODY: usize = 1600;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleText {
    pub category: String,
    pub title: String,
    pub body: String,
}

impl RuleText {
    fn checked(&self) -> Result<Self> {
        Ok(Self {
            category: text(&self.category, 50, "Kategorie", "Category")?,
            title: text(&self.title, 80, "Titel", "Title")?,
            body: text(&self.body, MAX_BODY, "Text", "Text")?,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuleVersion {
    /// 1 for the first publication.
    pub number: u32,
    pub text: RuleText,
    pub time: Time,
    pub by: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rule {
    pub id: u64,
    /// Changes that players cannot see yet.
    pub draft: Option<RuleText>,
    /// Oldest first; the last one is valid.
    pub versions: Vec<RuleVersion>,
    /// Withdrawn rules stay in the history but are no longer shown.
    #[serde(default)]
    pub withdrawn: bool,
    #[serde(default)]
    pub post: Option<Post>,
}

impl Record for Rule {
    const KIND: &'static str = "rule";
    fn id(&self) -> u64 {
        self.id
    }
}

impl Rule {
    pub fn published(&self) -> Option<&RuleVersion> {
        self.versions.last().filter(|_| !self.withdrawn)
    }

    /// The title, if the latest version has changed it. Discord limits how often
    /// a thread can be renamed, so it is not sent every time.
    pub fn new_title(&self) -> Option<&str> {
        let [.., before, now] = &self.versions[..] else {
            return None;
        };
        (before.text.title != now.text.title).then_some(now.text.title.as_str())
    }

    fn matches(&self, search: &str) -> bool {
        self.published().is_some_and(|version| {
            let text = &version.text;
            [&text.category, &text.title, &text.body]
                .iter()
                .any(|part| part.to_lowercase().contains(search))
        })
    }
}

fn find(tx: &impl Read, id: u64) -> Result<Rule> {
    tx.find(id)?
        .ok_or_else(|| refusal("Diese Regel gibt es nicht.", "This rule does not exist."))
}

/// Common frame of all changes by moderators.
fn manage<T>(
    guild: &Guild,
    actor: &Actor,
    change: impl FnOnce(&mut WriteTx) -> Result<T>,
) -> Result<T> {
    guild.db.write(|tx| {
        let settings = load(tx)?;
        require_feature(&settings, Feature::Rules)?;
        require_right(actor, &settings, Right::EditRules)?;
        change(tx)
    })
}

impl Guild {
    /// Published rules containing the text, by category and title. An empty
    /// search returns all of them.
    pub fn rules(&self, search: &str) -> Result<Vec<Rule>> {
        let search = search.trim().to_lowercase();
        let mut rules: Vec<Rule> = self.db.read(Read::all)?;
        rules.retain(|r| r.matches(&search));
        rules.sort_by_cached_key(|r| {
            r.published()
                .map(|v| (v.text.category.to_lowercase(), v.text.title.to_lowercase()))
        });
        Ok(rules)
    }

    /// Everything including drafts and withdrawn rules, newest first.
    pub fn all_rules(&self, actor: &Actor) -> Result<Vec<Rule>> {
        self.db.read(|tx| {
            require_right(actor, &load(tx)?, Right::EditRules)?;
            let mut rules: Vec<Rule> = tx.all()?;
            rules.reverse();
            Ok(rules)
        })
    }

    pub fn rule(&self, id: u64) -> Result<Rule> {
        self.db.read(|tx| find(tx, id))
    }

    /// Save a draft for a new rule (`None`) or for a new version of one.
    pub fn draft_rule(&self, actor: &Actor, id: Option<u64>, draft: &RuleText) -> Result<Rule> {
        manage(self, actor, |tx| {
            let mut rule = match id {
                Some(id) => find(tx, id)?,
                None => Rule {
                    id: tx.next_id::<Rule>()?,
                    draft: None,
                    versions: Vec::new(),
                    withdrawn: false,
                    post: None,
                },
            };
            rule.draft = Some(draft.checked()?);
            tx.save(&rule)?;
            Ok(rule)
        })
    }

    pub fn publish_rule(&self, actor: &Actor, id: u64) -> Result<Rule> {
        manage(self, actor, |tx| {
            let mut rule = find(tx, id)?;
            let text = rule
                .draft
                .take()
                .ok_or_else(|| refusal("Es gibt keinen Entwurf.", "There is no draft."))?;
            rule.versions.push(RuleVersion {
                number: u32::try_from(rule.versions.len())? + 1,
                text,
                time: now(),
                by: actor.user,
            });
            rule.withdrawn = false;
            tx.save(&rule)?;
            enqueue(tx, Task::ShowRule(id))?;
            Ok(rule)
        })
    }

    pub fn withdraw_rule(&self, actor: &Actor, id: u64) -> Result<Rule> {
        manage(self, actor, |tx| {
            let mut rule = find(tx, id)?;
            require(
                rule.published().is_some(),
                "Die Regel ist nicht veröffentlicht.",
                "The rule is not published.",
            )?;
            rule.withdrawn = true;
            tx.save(&rule)?;
            enqueue(tx, Task::ShowRule(id))?;
            Ok(rule)
        })
    }

    pub fn set_rule_post(&self, id: u64, post: Post) -> Result<()> {
        self.db.write(|tx| {
            let mut rule = find(tx, id)?;
            rule.post = Some(post);
            tx.save(&rule)
        })
    }
}
