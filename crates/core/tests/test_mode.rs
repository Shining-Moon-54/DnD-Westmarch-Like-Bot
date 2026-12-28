//! The copy for a test server: complete, but without a way to the real one.
mod world;

use std::fs;
use westmarch_core::{
    boundaries::Profile,
    config::{Paths, RuntimeConfig},
    guild::Guild,
    maps::{MapSource, MapTarget},
    quests::Post,
    settings::{Feature, Right},
    store::Database,
    test_mode::copy_instance,
};
use world::{actor, admin, info, sheet};

const REAL: u64 = 42;
const TEST: u64 = 43;

#[test]
fn a_copy_has_everything_except_ways_to_the_real_server() {
    let dir = tempfile::tempdir().unwrap();
    let from = Paths::new(dir.path().join("real"));
    let to = Paths::new(dir.path().join("test"));
    fs::create_dir(&from.root).unwrap();
    let config = "schema_version = 1\nlanguage = \"de\"\nguild_id = 42\n";
    fs::write(from.runtime(), config).unwrap();
    fs::write(from.vault(), "encrypted").unwrap();
    fs::write(from.server(), "address").unwrap();
    let guild = Guild::open(&from.database()).unwrap();
    let change = |s: &mut westmarch_core::settings::Settings| {
        s.features = Feature::OPTIONAL.into();
        s.quest_channel = Some(7);
        s.moderator_channel = Some(8);
        s.rules_forum = Some(9);
        s.website.domain = Some("westmarch.example.org".into());
        s.rights.insert(Right::EditRules, [5].into());
        s.modules.entry("raffle".into()).or_default().channel = Some(7);
        Ok(())
    };
    guild.configure(&admin(), change).unwrap();
    let mira = guild.create_character(&actor(5), sheet(1)).unwrap();
    guild
        .set_boundary_profile(
            &actor(5),
            None,
            Profile {
                hard: "synthetic private limit".into(),
                share: true,
                ..Profile::default()
            },
        )
        .unwrap();
    let file = fs::read(picture(dir.path())).unwrap();
    let source = MapSource::Upload(file);
    let map = guild.import_map(&admin(), &source, &MapTarget::Map, "Welt", false);
    map.unwrap();
    let offered = guild.create_quest(&admin(), info()).unwrap();
    guild.publish_quest(&admin(), offered.id).unwrap();
    let post = Post {
        channel: 7,
        message: 1,
    };
    guild.set_quest_post(offered.id, post).unwrap();
    assert!(!guild.pending_tasks().unwrap().is_empty());
    drop(guild);

    let db = Database::open(&from.database()).unwrap();
    assert!(copy_instance(&db, &from, &to, REAL).is_err());
    copy_instance(&db, &from, &to, TEST).unwrap();
    // Never over something that exists.
    assert!(copy_instance(&db, &from, &to, TEST).is_err());
    let before = db.export().unwrap();
    drop(db);

    let config: RuntimeConfig = to.load_runtime().unwrap();
    assert!(config.test && config.guild_id == TEST);
    assert!(to.vault().exists() && !to.server().exists());
    let copy = Guild::open(&to.database()).unwrap();
    assert_eq!(copy.own_characters(&actor(5)).unwrap()[0].id, mira.id);
    assert!(copy.boundary_profile(&actor(5), None).unwrap().is_empty());
    assert_eq!(copy.maps(&admin()).unwrap().len(), 1);
    assert!(to.maps().join("1/original.png").exists());
    assert!(copy.quest_for_post(offered.id).unwrap().post.is_none());
    assert!(copy.pending_tasks().unwrap().is_empty());
    let settings = copy.settings();
    assert!(settings.test && settings.has(Feature::Shop));
    assert!(!settings.has(Feature::Backups) && !settings.has(Feature::UpdateHints));
    assert!(settings.quest_channel.is_none() && settings.moderator_channel.is_none());
    assert!(settings.rules_forum.is_none() && settings.website.domain.is_none());
    assert!(settings.rights.is_empty() && settings.modules.is_empty());
    drop(copy);

    // Somebody loads real data into the test: the next start detaches it.
    Database::open(&to.database())
        .unwrap()
        .replace(&before)
        .unwrap();
    let copy = Guild::open(&to.database()).unwrap();
    assert_eq!(copy.settings().quest_channel, Some(7));
    copy.set_test(config.test).unwrap();
    assert!(copy.settings().quest_channel.is_none());
    assert!(copy.boundary_profile(&actor(5), None).unwrap().is_empty());
}

fn picture(folder: &std::path::Path) -> std::path::PathBuf {
    let path = folder.join("map.png");
    let encoder = png::Encoder::new(fs::File::create(&path).unwrap(), 20, 10);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[9; 200]).unwrap();
    path
}
