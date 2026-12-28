//! Reading character data of D&D Beyond (JSON) and comparing it with the
//! content allowed on this server. No network access here.
//!
//! NOTE: The format is not documented by D&D Beyond and may change. Read only
//! what is needed, and treat everything except name and classes as optional.
use crate::{
    characters::Sheet, config::Language, guild::refusal, settings::Settings, store::Record,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

/// Real characters have far fewer; protects the database from odd files.
const MAX_ENTRIES: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    Species,
    Class,
    Subclass,
    Background,
    Feat,
    Spell,
    Item,
    /// Abilities of class and species, and chosen options such as invocations.
    Feature,
}

impl EntryKind {
    pub fn name(self, language: Language) -> &'static str {
        let (de, en) = match self {
            Self::Species => ("Volk", "Species"),
            Self::Class => ("Klasse", "Class"),
            Self::Subclass => ("Unterklasse", "Subclass"),
            Self::Background => ("Hintergrund", "Background"),
            Self::Feat => ("Talent", "Feat"),
            Self::Spell => ("Zauber", "Spell"),
            Self::Item => ("Gegenstand", "Item"),
            Self::Feature => ("Merkmal", "Feature"),
        };
        language.text(de, en)
    }
}

/// One thing a character uses that moderators may want to check.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Entry {
    pub kind: EntryKind,
    pub name: String,
    pub homebrew: bool,
}

/// Contents of an imported character, stored next to it under the same number.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Contents {
    pub character: u64,
    pub entries: Vec<Entry>,
}

impl Record for Contents {
    const KIND: &'static str = "contents";
    fn id(&self) -> u64 {
        self.character
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    Blocked,
    /// On neither list. NOTE: Never treat this as allowed without saying so.
    Unknown,
}

/// The decisive list entry, not a judgment of the character's legality.
/// A block wins over an allowance, even if the allowance is more specific.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListMatch {
    BlockedName,
    BlockedHomebrew,
    AllowedName,
    AllowedHomebrew,
    Unlisted,
}

impl ListMatch {
    pub fn verdict(self) -> Verdict {
        match self {
            Self::BlockedName | Self::BlockedHomebrew => Verdict::Blocked,
            Self::AllowedName | Self::AllowedHomebrew => Verdict::Allowed,
            Self::Unlisted => Verdict::Unknown,
        }
    }

    pub fn explanation(self, language: Language) -> &'static str {
        let (de, en) = match self {
            Self::BlockedName => ("Name auf Sperrliste", "name on block list"),
            Self::BlockedHomebrew => ("Homebrew gesperrt", "homebrew blocked"),
            Self::AllowedName => ("Name auf Erlaubnisliste", "name on allow list"),
            Self::AllowedHomebrew => ("Homebrew erlaubt", "homebrew allowed"),
            Self::Unlisted => ("Kein Listentreffer", "no list match"),
        };
        language.text(de, en)
    }
}

impl Entry {
    /// Compare with the lists of the administrator. Blocking wins. If both
    /// entries on one list match, the specific name explains the result.
    pub fn list_match(&self, settings: &Settings) -> ListMatch {
        let name = self.name.to_lowercase();
        if settings.blocked_content.contains(&name) {
            ListMatch::BlockedName
        } else if self.homebrew && settings.blocked_content.contains("homebrew") {
            ListMatch::BlockedHomebrew
        } else if settings.allowed_content.contains(&name) {
            ListMatch::AllowedName
        } else if self.homebrew && settings.allowed_content.contains("homebrew") {
            ListMatch::AllowedHomebrew
        } else {
            ListMatch::Unlisted
        }
    }

    pub fn verdict(&self, settings: &Settings) -> Verdict {
        self.list_match(settings).verdict()
    }
}

/// Read the number from a link like `https://www.dndbeyond.com/characters/123`
/// (optionally with user name and share code) or from the number itself.
pub fn character_id(input: &str) -> Result<u64> {
    let input = input.trim();
    let number = match input.split_once("/characters/") {
        Some((_, rest)) => rest.split(['/', '?', '#']).next().unwrap_or_default(),
        None => input,
    };
    number.parse().ok().filter(|id| *id > 0).ok_or_else(|| {
        refusal(
            "Das ist kein Link zu einem Charakter auf D&D Beyond.",
            "This is not a link to a character on D&D Beyond.",
        )
    })
}

pub fn parse(json: &[u8]) -> Result<Sheet> {
    let unreadable = || {
        refusal(
            "Die Charakterdaten von D&D Beyond sind nicht lesbar.",
            "The character data from D&D Beyond cannot be read.",
        )
    };
    let root: Value = serde_json::from_slice(json).map_err(|_| unreadable())?;
    // The service wraps the character; exported files may not.
    let data = root.get("data").filter(|d| d.is_object()).unwrap_or(&root);

    let name = data["name"].as_str().ok_or_else(unreadable)?;
    let mut classes = Vec::new();
    let mut level = 0;
    for class in list(&data["classes"]) {
        let class_level = class["level"].as_u64().ok_or_else(unreadable)?;
        let class_name = class["definition"]["name"]
            .as_str()
            .ok_or_else(unreadable)?;
        classes.push(format!("{class_name} {class_level}"));
        level += class_level;
    }
    if classes.is_empty() {
        return Err(unreadable());
    }
    Ok(Sheet {
        name: name.chars().take(80).collect(),
        classes: classes.join(" / ").chars().take(100).collect(),
        level: u8::try_from(level).map_err(|_| unreadable())?,
        beyond_id: data["id"].as_u64(),
        contents: Some(entries(data)),
    })
}

/// The elements of a list; empty if it is missing or something else.
fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn entries(data: &Value) -> Vec<Entry> {
    // A set, because the same spell is often listed for several sources.
    let mut entries = BTreeSet::new();
    let mut add = |kind, definition: &Value, name: &str| {
        if let Some(name) = definition[name].as_str().filter(|n| !n.is_empty()) {
            entries.insert(Entry {
                kind,
                name: name.chars().take(100).collect(),
                homebrew: definition["isHomebrew"].as_bool().unwrap_or(false),
            });
        }
    };
    add(EntryKind::Species, &data["race"], "fullName");
    add(
        EntryKind::Background,
        &data["background"]["definition"],
        "name",
    );
    for class in list(&data["classes"]) {
        add(EntryKind::Class, &class["definition"], "name");
        add(EntryKind::Subclass, &class["subclassDefinition"], "name");
    }
    for feat in list(&data["feats"]) {
        add(EntryKind::Feat, &feat["definition"], "name");
    }
    for item in list(&data["inventory"]) {
        add(EntryKind::Item, &item["definition"], "name");
    }
    let by_class = list(&data["classSpells"]).flat_map(|c| list(&c["spells"]));
    let by_other = ["race", "class", "background", "item", "feat"]
        .into_iter()
        .flat_map(|source| list(&data["spells"][source]));
    for spell in by_class.chain(by_other) {
        add(EntryKind::Spell, &spell["definition"], "name");
    }
    for class in list(&data["classes"]) {
        let level = class["level"].as_u64().unwrap_or(0);
        for feature in list(&class["classFeatures"]) {
            let definition = &feature["definition"];
            // The list also contains what the character learns later.
            if definition["requiredLevel"].as_u64().unwrap_or(0) <= level {
                add(EntryKind::Feature, definition, "name");
            }
        }
    }
    for feature in list(&data["race"]["racialTraits"]) {
        add(EntryKind::Feature, &feature["definition"], "name");
    }
    for source in ["race", "class", "background", "item", "feat"] {
        for option in list(&data["options"][source]) {
            add(EntryKind::Feature, &option["definition"], "name");
        }
    }
    entries.into_iter().take(MAX_ENTRIES).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn links_and_numbers_are_understood() {
        for input in [
            "123",
            " https://www.dndbeyond.com/characters/123 ",
            "https://www.dndbeyond.com/characters/123/abc?x=1",
            "https://www.dndbeyond.com/profile/someone/characters/123",
        ] {
            assert_eq!(character_id(input).unwrap(), 123, "{input}");
        }
        for input in ["", "0", "abc", "https://www.dndbeyond.com/characters/../x"] {
            assert!(character_id(input).is_err(), "{input}");
        }
    }

    #[test]
    fn import_adds_levels_and_judges_contents() {
        let json = json!({"success": true, "data": {
            "id": 5, "name": "Mira",
            "race": {"fullName": "Wood Elf", "isHomebrew": false,
                "racialTraits": [{"definition": {"name": "Trance"}}]},
            "options": {"race": null, "class": [{"definition": {"name": "Devil's Sight"}}]},
            "classes": [
                {"level": 3, "definition": {"name": "Wizard"}, "subclassDefinition": {"name": "Evoker"},
                    "classFeatures": [
                        {"definition": {"name": "Arcane Recovery", "requiredLevel": 1}},
                        {"definition": {"name": "Spell Mastery", "requiredLevel": 18}},
                    ]},
                {"level": 2, "definition": {"name": "Rogue"}, "subclassDefinition": null},
            ],
            "feats": [{"definition": {"name": "Alert"}}],
            "spells": {"race": null, "feat": [{"definition": {"name": "Shield"}}]},
            "classSpells": [{"spells": [{"definition": {"name": "Shield"}}]}],
            "inventory": [{"definition": {"name": "Big Sword", "isHomebrew": true}}],
        }});
        let sheet = parse(json.to_string().as_bytes()).unwrap();
        assert_eq!((sheet.level, sheet.beyond_id), (5, Some(5)));
        assert_eq!(sheet.classes, "Wizard 3 / Rogue 2");
        let contents = sheet.contents.unwrap();
        let features = contents.iter().filter(|e| e.kind == EntryKind::Feature);
        let features: Vec<_> = features.map(|e| e.name.as_str()).collect();
        assert_eq!(features, ["Arcane Recovery", "Devil's Sight", "Trance"]);
        assert_eq!(contents.len(), 10);

        let mut settings = Settings::default();
        settings.allowed_content.insert("shield".into());
        settings.blocked_content.insert("homebrew".into());
        let verdict = |name: &str| {
            let entry = contents.iter().find(|e| e.name == name).unwrap();
            entry.verdict(&settings)
        };
        assert_eq!(verdict("Shield"), Verdict::Allowed);
        assert_eq!(verdict("Big Sword"), Verdict::Blocked);
        assert_eq!(verdict("Alert"), Verdict::Unknown);
    }

    #[test]
    fn list_matches_explain_the_decisive_rule() {
        let mut settings = Settings::default();
        let mut entry = Entry {
            kind: EntryKind::Feature,
            name: "Synthetic Feature".into(),
            homebrew: true,
        };
        assert_eq!(entry.list_match(&settings), ListMatch::Unlisted);
        settings.allowed_content.insert("homebrew".into());
        assert_eq!(entry.list_match(&settings), ListMatch::AllowedHomebrew);
        settings.allowed_content.insert("synthetic feature".into());
        assert_eq!(entry.list_match(&settings), ListMatch::AllowedName);

        // A general homebrew block overrides a specific allowance.
        settings.blocked_content.insert("homebrew".into());
        assert_eq!(entry.list_match(&settings), ListMatch::BlockedHomebrew);
        assert_eq!(entry.verdict(&settings), Verdict::Blocked);
        settings.blocked_content.insert("synthetic feature".into());
        assert_eq!(entry.list_match(&settings), ListMatch::BlockedName);
        assert_eq!(entry.verdict(&settings), Verdict::Blocked);

        settings.blocked_content.remove("synthetic feature");
        entry.homebrew = false;
        assert_eq!(entry.list_match(&settings), ListMatch::AllowedName);
        assert_eq!(entry.verdict(&settings), Verdict::Allowed);
        settings.allowed_content.remove("synthetic feature");
        assert_eq!(entry.list_match(&settings), ListMatch::Unlisted);
        assert_eq!(entry.verdict(&settings), Verdict::Unknown);
    }

    #[test]
    fn unusable_files_are_refused() {
        for json in ["", "[]", "{}", r#"{"name":"A","classes":[]}"#] {
            assert!(parse(json.as_bytes()).is_err(), "{json}");
        }
    }
}
