//! Backups: what they contain, when they happen, and going back to one.
mod world;

use std::{fs, path::PathBuf};
use westmarch_core::{
    backups::Backups,
    config::Paths,
    guild::{Guild, Task},
    maps::{MapSource, MapTarget},
    settings::Feature,
    store::Database,
};
use world::{admin, HOUR};

const NOON: i64 = 1_800_000_000;
const DAY: i64 = 24 * HOUR;

/// An instance on the disk, as the program uses it.
struct Instance {
    guild: Guild,
    paths: Paths,
    backups: Backups,
    dir: tempfile::TempDir,
}

fn instance() -> Instance {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path().join("data"));
    fs::create_dir(&paths.root).unwrap();
    let guild = Guild::open(&paths.database()).unwrap();
    let change = |s: &mut westmarch_core::settings::Settings| {
        s.features = [Feature::Maps, Feature::Backups].into();
        s.moderator_channel = Some(88);
        s.backups.keep = 2;
        Ok(())
    };
    guild.configure(&admin(), change).unwrap();
    Instance {
        guild,
        backups: Backups::new(paths.clone(), None),
        paths,
        dir,
    }
}

fn picture(shade: u8) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, 40, 30);
    encoder.set_color(png::ColorType::Grayscale);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[shade; 1200]).unwrap();
    writer.finish().unwrap();
    file
}

impl Instance {
    fn add_map(&self, title: &str, shade: u8) -> u64 {
        let source = MapSource::Upload(picture(shade));
        let guild = &self.guild;
        let map = guild.import_map(&admin(), &source, &MapTarget::Map, title, false);
        map.unwrap().id
    }

    fn titles(&self) -> Vec<String> {
        let maps = self.guild.maps(&admin()).unwrap();
        maps.into_iter().map(|map| map.title).collect()
    }

    fn back_up(&self, now: i64) -> PathBuf {
        let saved = self.guild.back_up(&self.backups, now).unwrap();
        assert_eq!(saved.missing_maps, 0);
        self.backups.folder().join(saved.backup.name)
    }

    fn shared_maps(&self) -> usize {
        let maps = self.backups.folder().join("maps");
        fs::read_dir(maps).unwrap().count()
    }
}

#[test]
fn automatic_backups_follow_the_settings() {
    let world = instance();
    let due = |now| {
        let saved = world.guild.back_up_if_due(&world.backups, now).unwrap();
        saved.is_some()
    };
    assert!(due(NOON));
    assert!(!due(NOON + DAY - 1));
    assert!(due(NOON + DAY));
    // Something of somebody else in the folder stays.
    let other = world.backups.folder().join("2020-01-01");
    fs::create_dir(&other).unwrap();
    assert!(due(NOON + 2 * DAY));
    let kept = world.backups.list().unwrap();
    let times: Vec<_> = kept.iter().map(|backup| backup.time).collect();
    assert_eq!(times, [NOON + DAY, NOON + 2 * DAY]);
    assert!(other.exists());

    let off = |s: &mut westmarch_core::settings::Settings| {
        s.features.remove(&Feature::Backups);
        Ok(())
    };
    world.guild.configure(&admin(), off).unwrap();
    assert!(!due(NOON + 9 * DAY));
    let wrong = |s: &mut westmarch_core::settings::Settings| {
        s.backups.keep = 0;
        Ok(())
    };
    assert!(world.guild.configure(&admin(), wrong).is_err());
}

/// The images are stored once, and deleted with the last backup using them.
#[test]
fn maps_are_shared_by_backups() {
    let world = instance();
    let first = world.add_map("Alt", 10);
    world.back_up(NOON);
    world.add_map("Neu", 20);
    world.back_up(NOON + 1);
    assert_eq!(world.shared_maps(), 2);
    world.guild.delete_map(&admin(), first).unwrap();
    world.back_up(NOON + 2);
    assert_eq!(world.shared_maps(), 2);
    world.back_up(NOON + 3);
    assert_eq!(world.shared_maps(), 1);
}

#[test]
fn two_backups_within_a_second_are_both_kept() {
    let world = instance();
    assert!(world.back_up(NOON) != world.back_up(NOON));
    assert_eq!(world.backups.list().unwrap().len(), 2);
}

#[test]
fn restoring_brings_back_data_and_images() {
    let world = instance();
    let old = world.add_map("Alt", 10);
    let backup = world.back_up(NOON);
    world.guild.delete_map(&admin(), old).unwrap();
    world.add_map("Neu", 20);

    let Instance {
        guild,
        paths,
        backups,
        dir,
    } = world;
    drop(guild);
    // The number of the old image is used by another image now.
    fs::rename(paths.maps().join("2"), paths.maps().join("1")).unwrap();
    let database = Database::open(&paths.database()).unwrap();
    backups.restore(&database, &backup).unwrap();
    drop(database);
    let world = Instance {
        guild: Guild::open(&paths.database()).unwrap(),
        paths,
        backups,
        dir,
    };
    assert_eq!(world.titles(), ["Alt"]);
    let restored = fs::read(world.paths.maps().join("1/original.png")).unwrap();
    assert!(restored == picture(10));
    // The other image is set aside, not deleted.
    let aside = fs::read_dir(world.paths.maps()).unwrap().flatten();
    let aside = aside.filter(|entry| entry.file_name().to_string_lossy().starts_with("old-1-"));
    assert_eq!(aside.count(), 1);
    // New maps still get a free number.
    world.add_map("Danach", 30);
    assert_eq!(world.titles().len(), 2);
}

#[test]
fn a_damaged_backup_changes_nothing() {
    let world = instance();
    world.add_map("Alt", 10);
    let backup = world.back_up(NOON);
    let file = backup.join("community.jsonl");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("Alt", "Neu")).unwrap();
    drop(world.guild);
    let database = Database::open(&world.paths.database()).unwrap();
    let before = database.export().unwrap();
    assert!(world.backups.restore(&database, &backup).is_err());

    // Names in a backup must not lead out of its folder.
    fs::write(&file, text).unwrap();
    let manifest = backup.join("backup.json");
    let list = fs::read_to_string(&manifest).unwrap();
    let place = list.find("\"1-").unwrap() + 1;
    let list = format!("{}../../data/maps/{}", &list[..place], &list[place..]);
    fs::write(&manifest, list).unwrap();
    assert!(world.backups.restore(&database, &backup).is_err());
    assert!(database.export().unwrap() == before);
}

#[test]
fn a_new_instance_also_gets_the_configuration() {
    let world = instance();
    let paths = &world.paths;
    fs::write(paths.runtime(), "runtime").unwrap();
    fs::write(paths.bootstrap(), "plain token").unwrap();
    fs::create_dir(paths.programs()).unwrap();
    fs::write(paths.program("ab12"), "code").unwrap();
    let backup = world.back_up(NOON);
    assert!(!backup.join("bootstrap.toml").exists());
    // Never over an existing instance.
    assert!(world.backups.restore_configuration(&backup).is_err());

    let new = Paths::new(world.dir.path().join("new"));
    fs::create_dir(&new.root).unwrap();
    let backups = Backups::new(new.clone(), None);
    backups.restore_configuration(&backup).unwrap();
    assert_eq!(fs::read_to_string(new.runtime()).unwrap(), "runtime");
    assert_eq!(fs::read_to_string(new.program("ab12")).unwrap(), "code");
}

/// If the other disk is not connected, nothing lands on the wrong one.
#[test]
fn failures_are_reported_once() {
    let world = instance();
    let folder = world.dir.path().join("usb");
    let backups = Backups::new(world.paths.clone(), Some(folder.clone()));
    for _ in 0..2 {
        assert!(world.guild.back_up_if_due(&backups, NOON).is_err());
    }
    assert!(backups.has_failed() && !folder.exists());
    let tasks = world.guild.pending_tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert!(matches!(tasks[0].task, Task::Post { channel: 88, .. }));

    fs::create_dir(&folder).unwrap();
    assert!(world
        .guild
        .back_up_if_due(&backups, NOON)
        .unwrap()
        .is_some());
    assert!(!backups.has_failed());
}
