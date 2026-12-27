//! Community data for programs of others: modules and portals.
//!
//! NOTE: Others depend on these names. Fields may be added, but never removed
//! or changed. Whoever calls this has already checked what the person may see.
use crate::{characters::Character, quests::Quest, rules::Rule};
use serde_json::{json, Value};

pub fn character(character: &Character) -> Value {
    json!({
        "id": character.id,
        "player": character.owner.to_string(),
        "name": character.name,
        "classes": character.classes,
        "level": character.level,
    })
}

/// A character for its own player.
pub fn own_character(character: &Character) -> Value {
    let mut value = self::character(character);
    value["status"] = json!(character.status);
    value["xp"] = json!(character.xp);
    value
}

/// NOTE: Applications and hidden warnings are private.
pub fn quest(quest: &Quest) -> Value {
    json!({
        "id": quest.id,
        "dm": quest.dm.to_string(),
        "status": quest.status,
        "title": quest.info.title,
        "description": quest.info.description,
        "start": quest.info.start,
        "minutes": quest.info.minutes,
        "max_players": quest.info.max_players,
    })
}

/// Only the published text; `None` for drafts and withdrawn rules.
pub fn rule(rule: &Rule) -> Option<Value> {
    let version = rule.published()?;
    Some(json!({
        "id": rule.id,
        "category": version.text.category,
        "title": version.text.title,
        "text": version.text.body,
        "version": version.number,
        "time": version.time,
    }))
}
