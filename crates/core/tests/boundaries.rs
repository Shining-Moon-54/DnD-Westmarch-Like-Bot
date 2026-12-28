//! Safety boundaries: the same tests run against redb and PostgreSQL.
mod world;

use westmarch_core::{
    boundaries::Profile,
    guild::{now, Guild},
    store::Database,
    summary,
};
use world::{actor, admin, dm, refused, World, HOUR};

const PRIVATE: &str = "synthetic-private-boundary";
const SPECIFIC: &str = "synthetic-character-boundary";

fn profile(value: &str, share: bool) -> Profile {
    Profile {
        hard: value.into(),
        share,
        ..Profile::default()
    }
}

#[test]
fn consent_and_lifetime_are_checked_on_every_read() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let owner = actor(5);
    let character = world.character(5, 3);
    let other = world.character(6, 3);
    let quest = world.open_quest(|_| {});
    assert!(guild.boundary_profile(&owner, None).unwrap().is_empty());
    guild
        .set_boundary_profile(&owner, None, profile(PRIVATE, false))
        .unwrap();
    guild
        .set_boundary_profile(&owner, Some(character.id), profile(SPECIFIC, true))
        .unwrap();
    refused(guild.boundary_profile(&admin(), Some(character.id)));
    refused(guild.set_boundary_profile(&owner, Some(other.id), profile(PRIVATE, true)));
    assert!(guild.boundary_profile(&admin(), None).unwrap().is_empty());

    guild
        .apply(&owner, quest, character.id, "temporary-note")
        .unwrap();
    assert!(guild.quest_boundaries(&dm(), quest).unwrap().is_empty());
    refused(guild.quest_boundaries(&admin(), quest));
    refused(guild.quest_boundaries(&actor(6), quest));
    guild.select_players(&dm(), quest, &[5]).unwrap();
    let shared = guild.quest_boundaries(&dm(), quest).unwrap();
    assert_eq!(shared.len(), 1);
    assert!(shared[0].account.is_none());
    assert!(shared[0]
        .specific
        .as_ref()
        .is_some_and(|p| p.hard == SPECIFIC));
    let messages = world.messages(dm().user).join("\n");
    assert!(messages.contains("Spielgrenzen") || messages.contains("safety boundaries"));
    assert!(!messages.contains(SPECIFIC));
    assert!(!messages.contains(PRIVATE));
    guild
        .set_boundary_profile(&owner, None, profile(PRIVATE, true))
        .unwrap();
    assert!(guild.quest_boundaries(&dm(), quest).unwrap()[0]
        .account
        .as_ref()
        .is_some_and(|p| p.hard == PRIVATE));
    let active = guild.quest(&dm(), quest).unwrap();
    for data in [
        serde_json::to_string(&active).unwrap(),
        summary::quest(&active).to_string(),
    ] {
        assert!(!data.contains(PRIVATE));
        assert!(!data.contains(SPECIFIC));
    }

    guild.select_players(&dm(), quest, &[]).unwrap();
    assert!(guild.quest_boundaries(&dm(), quest).unwrap().is_empty());
    guild.select_players(&dm(), quest, &[5]).unwrap();
    guild
        .set_boundary_profile(&owner, Some(character.id), Profile::default())
        .unwrap();
    assert!(guild.quest_boundaries(&dm(), quest).unwrap()[0]
        .specific
        .is_none());
    guild.start_quest(&dm(), quest).unwrap();
    assert_eq!(guild.quest_boundaries(&dm(), quest).unwrap().len(), 1);
    guild.complete_quest(&dm(), quest, 120, &[5]).unwrap();
    refused(guild.quest_boundaries(&dm(), quest));
    let archived = guild.quest(&admin(), quest).unwrap();
    assert!(archived.applications.iter().all(|a| a.note.is_empty()));
    let archive = serde_json::to_string(&archived).unwrap();
    assert!(!archive.contains("temporary-note"));
    assert!(!archive.contains(PRIVATE));
    assert!(!archive.contains(SPECIFIC));
    assert!(guild.boundary_profile(&owner, None).unwrap().hard == PRIVATE);
    guild.delete_all_boundaries(&owner).unwrap();
    assert!(guild.boundary_profile(&owner, None).unwrap().is_empty());
}

#[test]
fn automatic_selection_and_revocation() {
    let world = World::new(|s| s.auto_select = true);
    let guild = &world.guild;
    let owner = actor(5);
    let character = world.character(5, 3);
    guild
        .set_boundary_profile(&owner, None, profile(PRIVATE, true))
        .unwrap();
    let quest = world.open_quest(|_| {});
    guild.apply(&owner, quest, character.id, "").unwrap();
    guild.process_due_quests(now() + 25 * HOUR).unwrap();
    assert_eq!(guild.quest_boundaries(&dm(), quest).unwrap().len(), 1);
    assert!(world
        .messages(dm().user)
        .iter()
        .any(|m| m.contains("Spielgrenzen") || m.contains("safety boundaries")));
    guild
        .set_boundary_profile(&owner, None, profile(PRIVATE, false))
        .unwrap();
    assert!(guild.quest_boundaries(&dm(), quest).unwrap().is_empty());
    assert!(guild.boundary_profile(&owner, None).unwrap().hard == PRIVATE);
    guild.cancel_quest(&dm(), quest).unwrap();
    refused(guild.quest_boundaries(&dm(), quest));
}

#[test]
fn persistent_records_reopen_delete_and_filter_test_exports() {
    let dir = tempfile::tempdir().unwrap();
    let postgres = std::env::var("WESTMARCH_TEST_POSTGRES")
        .ok()
        .map(|base| world::server::create(&base));
    let path = dir.path().join("boundaries.redb");
    let open = || match &postgres {
        Some(address) => Database::open_server(world::server::address(address)).unwrap(),
        None => Database::open(&path).unwrap(),
    };
    let owner = actor(5);
    let guild = Guild::new(open(), dir.path().join("maps")).unwrap();
    guild
        .set_boundary_profile(&owner, None, profile(PRIVATE, true))
        .unwrap();
    refused(guild.set_boundary_profile(&owner, None, profile(&"x".repeat(301), true)));
    drop(guild);
    let db = open();
    let old_backup = db.export().unwrap();
    assert!(String::from_utf8_lossy(&old_backup).contains(PRIVATE));
    assert!(!String::from_utf8_lossy(&db.export_for_test().unwrap()).contains(PRIVATE));
    drop(db);
    let guild = Guild::new(open(), dir.path().join("maps")).unwrap();
    let saved = guild.boundary_profile(&owner, None).unwrap();
    assert!(saved.hard == PRIVATE && saved.share);
    guild.delete_all_boundaries(&owner).unwrap();
    drop(guild);
    let db = open();
    assert!(!String::from_utf8_lossy(&db.export().unwrap()).contains(PRIVATE));
    assert!(String::from_utf8_lossy(&old_backup).contains(PRIVATE));
    drop(db);
    let guild = Guild::new(open(), dir.path().join("maps")).unwrap();
    assert!(guild.boundary_profile(&owner, None).unwrap().is_empty());
}
