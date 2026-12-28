//! Backups in a folder: automatic ones while the bot runs, and by hand.
//!
//! The folder contains:
//! - `<time>/community.jsonl`: the community data, the same as an export
//! - `<time>/backup.json`: which maps and modules belong to it
//! - `<time>/*.toml`, `modules.json`: configuration; secrets stay encrypted
//! - `maps/<image>-<checksum>/`, `modules/<checksum>.wasm`: shared by all
//!   backups, because they are large and never change
//!
//! NOTE: Everything here waits for the disk. A finished backup is never
//! changed, and unfinished ones have another name.
use crate::{
    config::{atomic_write, Paths},
    guild::{enqueue, refusal, Guild, Refusal, Task, Time},
    maps::Map,
    settings::Feature,
    store::{check_export, Database, Read},
};
use anyhow::{bail, ensure, Context, Result};
use jiff::{civil::DateTime, tz::TimeZone, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

const DATA: &str = "community.jsonl";
const MANIFEST: &str = "backup.json";
const MAPS: &str = "maps";
const MODULES: &str = "modules";
const UNFINISHED: &str = ".unfinished-";
/// Names of the backups, in UTC. Their alphabetical order is that of time.
const NAME: &str = "%Y-%m-%d_%H-%M-%S";
const DAY: Time = 24 * 60 * 60;

/// Chosen by administrators; automatic only with `Feature::Backups`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupSettings {
    pub every_days: u32,
    /// How many backups stay. The oldest are deleted.
    pub keep: u32,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            every_days: 1,
            keep: 14,
        }
    }
}

/// What belongs to a backup besides its own files. NOTE: Part of the file
/// format; new fields need `#[serde(default)]`.
#[derive(Default, Serialize, Deserialize)]
struct Manifest {
    /// Program version, only for people.
    version: String,
    /// Number of the image and its folder in `maps`.
    maps: BTreeMap<u64, String>,
    /// Files in `modules`.
    modules: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    pub name: String,
    pub time: Time,
}

/// What was saved.
pub struct Saved {
    pub backup: Backup,
    /// Images that belong to a map but are not on the disk anymore.
    pub missing_maps: usize,
}

/// The place for the backups of one instance.
pub struct Backups {
    paths: Paths,
    folder: PathBuf,
    /// Chosen by the operator, for example on another disk.
    is_elsewhere: bool,
    /// Held while a backup is being made.
    running: Mutex<()>,
    /// Whether the last attempt did not work.
    failed: AtomicBool,
}

impl Backups {
    /// Without a `folder`, the backups are next to the data.
    pub fn new(paths: Paths, folder: Option<PathBuf>) -> Self {
        Self {
            is_elsewhere: folder.is_some(),
            folder: folder.unwrap_or_else(|| paths.root.join("backups")),
            paths,
            running: Mutex::new(()),
            failed: AtomicBool::new(false),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn is_elsewhere(&self) -> bool {
        self.is_elsewhere
    }

    pub fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// Finished backups, the oldest first.
    pub fn list(&self) -> Result<Vec<Backup>> {
        list(&self.folder)
    }

    /// Save everything and check what was written. Can take minutes if there
    /// are new maps.
    pub fn create(&self, db: &Database, now: Time) -> Result<Saved> {
        let _one_at_a_time = self.running.try_lock().map_err(|_| {
            refusal(
                "Gerade läuft schon eine Sicherung.",
                "Another backup is already running.",
            )
        })?;
        // NOTE: Never create a folder the operator has chosen. If the other
        // disk is not connected, the backup would land on the wrong one.
        if !self.is_elsewhere {
            create_private(&self.folder)?;
        }
        ensure!(
            self.folder.is_dir(),
            "The folder for backups does not exist"
        );
        remove_unfinished(&self.folder);

        // Two within one second are possible: going back to a backup makes one
        // first. The later one gets the next free second.
        let mut backup = Backup {
            name: name(now)?,
            time: now,
        };
        while self.folder.join(&backup.name).exists() {
            backup.time += 1;
            backup.name = name(backup.time)?;
        }
        let target = self.folder.join(&backup.name);
        // NOTE: Data before images, so that a map added meanwhile cannot be
        // in the data without its image. Images themselves never change.
        let data = db.export()?;
        let mut manifest = Manifest {
            version: crate::VERSION.into(),
            ..Manifest::default()
        };
        let images = images(db)?;
        for image in &images {
            if let Some(folder) = self.save_map(*image)? {
                manifest.maps.insert(*image, folder);
            }
        }
        manifest.modules = self.save_modules()?;

        let unfinished = unfinished(&self.folder)?;
        atomic_write(&unfinished.path().join(DATA), &data)?;
        for file in self.configuration() {
            let copy = unfinished.path().join(file.file_name().context("No name")?);
            match fs::read(&file) {
                Ok(content) => atomic_write(&copy, &content)?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        atomic_write(
            &unfinished.path().join(MANIFEST),
            &serde_json::to_vec_pretty(&manifest)?,
        )?;
        check_export(&fs::read(unfinished.path().join(DATA))?)?;
        finish(&unfinished, &target)?;
        Ok(Saved {
            backup,
            missing_maps: images.len() - manifest.maps.len(),
        })
    }

    /// Delete all but the newest `keep` backups, and shared files that no
    /// remaining backup needs.
    pub fn clean_up(&self, keep: u32) -> Result<()> {
        let mut backups = self.list()?;
        let keep = usize::try_from(keep.max(1))?;
        let old = backups.len().saturating_sub(keep);
        for backup in backups.drain(..old) {
            fs::remove_dir_all(self.folder.join(&backup.name))?;
        }
        // NOTE: If one of them is unreadable, `?` keeps all shared files.
        let (mut maps, mut modules) = (BTreeSet::new(), BTreeSet::new());
        for backup in &backups {
            let manifest = read_manifest(&self.folder.join(&backup.name))?;
            maps.extend(manifest.maps.into_values());
            modules.extend(manifest.modules);
        }
        for entry in entries(&self.folder.join(MAPS))? {
            if !maps.contains(&entry) {
                fs::remove_dir_all(self.folder.join(MAPS).join(entry))?;
            }
        }
        for entry in entries(&self.folder.join(MODULES))? {
            if !modules.contains(&entry) {
                fs::remove_file(self.folder.join(MODULES).join(entry))?;
            }
        }
        Ok(())
    }

    /// `None` if the images are gone.
    fn save_map(&self, image: u64) -> Result<Option<String>> {
        let source = self.paths.maps().join(image.to_string());
        let Some(checksum) = map_checksum(&source)? else {
            return Ok(None);
        };
        // NOTE: The number alone is not enough. After restoring older data, a
        // new map can get the number of a deleted one.
        let folder = format!("{image}-{checksum}");
        let target = self.folder.join(MAPS).join(&folder);
        if !target.exists() && copy_map(&source, &target).is_err() {
            // Somebody may have deleted the map just now. Everything else is
            // a problem, for example a full disk.
            ensure!(!source.exists(), "Cannot copy a map to the backup");
            return Ok(None);
        }
        Ok(Some(folder))
    }

    fn save_modules(&self) -> Result<BTreeSet<String>> {
        let files = module_files(&self.paths)?;
        let folder = self.folder.join(MODULES);
        create_private(&folder)?;
        for file in &files {
            let copy = folder.join(file);
            if !copy.exists() {
                atomic_write(&copy, &fs::read(self.paths.programs().join(file))?)?;
            }
        }
        Ok(files)
    }

    /// Small files of the instance. NOTE: The token, the key of the AI and the
    /// address of the server are encrypted in them. `bootstrap.toml` is
    /// missing on purpose, because it can contain the token as plain text.
    fn configuration(&self) -> [PathBuf; 5] {
        let paths = &self.paths;
        [
            paths.runtime(),
            paths.vault(),
            paths.server(),
            paths.ai(),
            paths.module_state(),
        ]
    }

    /// Whether this instance was never set up, so that a backup can bring its
    /// configuration along.
    pub fn is_new_instance(&self) -> bool {
        let files = self.configuration();
        !files.iter().any(|file| file.exists()) && !self.paths.database().exists()
    }

    /// Take configuration and modules from a backup for a new instance.
    pub fn restore_configuration(&self, backup: &Path) -> Result<()> {
        ensure!(self.is_new_instance(), "The instance is already set up");
        let manifest = read_manifest(backup)?;
        create_private(&self.paths.programs())?;
        for file in &manifest.modules {
            let content = fs::read(shared(backup, MODULES)?.join(plain(file)?))?;
            atomic_write(&self.paths.programs().join(file), &content)?;
        }
        for file in self.configuration() {
            let copy = backup.join(file.file_name().context("No name")?);
            if copy.exists() {
                atomic_write(&file, &fs::read(copy)?)?;
            }
        }
        Ok(())
    }

    /// Replace the community data by that of a backup. Returns the number of
    /// records. Existing images are kept, so nothing is lost.
    pub fn restore(&self, db: &Database, backup: &Path) -> Result<usize> {
        let data = fs::read(backup.join(DATA)).context("Cannot read the backup")?;
        // Before anything is changed.
        check_export(&data)?;
        let manifest = read_manifest(backup)?;
        for (image, folder) in &manifest.maps {
            let source = shared(backup, MAPS)?.join(plain(folder)?);
            let target = self.paths.maps().join(image.to_string());
            let checksum = map_checksum(&source)?.context("A map of the backup is missing")?;
            match map_checksum(&target)? {
                Some(existing) if existing == checksum => continue,
                // Another map with the same number.
                Some(existing) => fs::rename(
                    &target,
                    self.paths.maps().join(format!("old-{image}-{existing}")),
                )?,
                None => {}
            }
            copy_map(&source, &target)?;
        }
        db.replace(&data)
    }
}

/// Finished backups in `folder`, the oldest first.
pub fn list(folder: &Path) -> Result<Vec<Backup>> {
    // NOTE: Only names we would choose ourselves. `clean_up` deletes what is
    // listed here, and must never touch folders of somebody else.
    let backup = |entry: String| {
        let time = DateTime::strptime(NAME, &entry).ok()?;
        let time = TimeZone::UTC.to_timestamp(time).ok()?.as_second();
        let is_ours = name(time).ok()? == entry && folder.join(&entry).join(MANIFEST).exists();
        is_ours.then_some(Backup { name: entry, time })
    };
    Ok(entries(folder)?.into_iter().filter_map(backup).collect())
}

fn name(time: Time) -> Result<String> {
    Ok(Timestamp::from_second(time)?.strftime(NAME).to_string())
}

pub(crate) fn module_files(paths: &Paths) -> Result<BTreeSet<String>> {
    let files = entries(&paths.programs())?.into_iter();
    Ok(files.filter(|name| name.ends_with(".wasm")).collect())
}

/// Numbers of all images the data mentions.
pub(crate) fn images(db: &Database) -> Result<BTreeSet<u64>> {
    let maps: Vec<Map> = db.read(Read::all)?;
    let layers = maps.iter().flat_map(|map| &map.layers);
    let layers = layers.map(|layer| layer.image.id);
    Ok(maps.iter().map(|map| map.image.id).chain(layers).collect())
}

/// Start of the checksum of the list of tiles, which contains the checksums of
/// all tiles. `None` if there is no such map.
fn map_checksum(folder: &Path) -> Result<Option<String>> {
    match fs::read(folder.join(crate::tiles::MANIFEST)) {
        Ok(list) => Ok(Some(hex::encode(&Sha256::digest(list)[..8]))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn read_manifest(backup: &Path) -> Result<Manifest> {
    let file = fs::read(backup.join(MANIFEST)).context("This is not a backup")?;
    serde_json::from_slice(&file).context("The backup is damaged")
}

/// Folder with files that several backups use, next to the backup.
fn shared(backup: &Path, name: &str) -> Result<PathBuf> {
    // `.` and links have no usable parent by themselves.
    let backup = backup.canonicalize()?;
    Ok(backup.parent().context("Missing folder")?.join(name))
}

/// NOTE: Backups can come from elsewhere; a name must not lead out of the
/// folder.
fn plain(name: &str) -> Result<&str> {
    let is_plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'.';
    if name.starts_with('.') || !name.bytes().all(is_plain) {
        bail!("The backup is damaged");
    }
    Ok(name)
}

/// Sorted names. A folder that does not exist is empty.
fn entries(folder: &Path) -> Result<Vec<String>> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut names = Vec::new();
    for entry in entries {
        names.extend(entry?.file_name().into_string());
    }
    names.sort();
    Ok(names)
}

/// Readable by the current user only, because backups contain personal data.
pub(crate) fn create_private(folder: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder).context("Cannot create a folder")
}

/// Is deleted again if something fails.
fn unfinished(folder: &Path) -> Result<tempfile::TempDir> {
    Ok(tempfile::Builder::new()
        .prefix(UNFINISHED)
        .tempdir_in(folder)?)
}

fn finish(unfinished: &tempfile::TempDir, target: &Path) -> Result<()> {
    fs::rename(unfinished.path(), target).context("Cannot finish the backup")
}

/// What a sudden stop has left behind.
fn remove_unfinished(folder: &Path) {
    for place in [folder.to_owned(), folder.join(MAPS)] {
        for entry in entries(&place).unwrap_or_default() {
            if entry.starts_with(UNFINISHED) {
                let _ = fs::remove_dir_all(place.join(entry));
            }
        }
    }
}

/// Complete or not at all.
pub(crate) fn copy_map(source: &Path, target: &Path) -> Result<()> {
    let parent = target.parent().context("Missing folder")?;
    create_private(parent)?;
    let copy = unfinished(parent)?;
    copy_folder(source, copy.path())?;
    finish(&copy, target)
}

fn copy_folder(source: &Path, target: &Path) -> Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let copy = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir(&copy)?;
            copy_folder(&entry.path(), &copy)?;
        } else {
            let mut from = fs::File::open(entry.path())?;
            let mut to = fs::File::create(&copy)?;
            io::copy(&mut from, &mut to)?;
            // Otherwise a power cut could leave empty files with good names.
            to.sync_all()?;
        }
    }
    Ok(())
}

impl Guild {
    /// Make a backup and delete those that are too old.
    pub fn back_up(&self, backups: &Backups, now: Time) -> Result<Saved> {
        let result = backups.create(&self.db, now).and_then(|saved| {
            backups.clean_up(self.settings().backups.keep)?;
            Ok(saved)
        });
        // A second one at the same time is refused, but nothing is wrong.
        if !result.as_ref().is_err_and(|error| error.is::<Refusal>()) {
            backups.failed.store(result.is_err(), Ordering::Relaxed);
        }
        result
    }

    /// The automatic backup. `None` if it is switched off or not time yet.
    /// Moderators are told once if it does not work.
    pub fn back_up_if_due(&self, backups: &Backups, now: Time) -> Result<Option<Saved>> {
        let settings = self.settings();
        if !settings.has(Feature::Backups) {
            return Ok(None);
        }
        let newest = backups.list()?.pop();
        let pause = Time::from(settings.backups.every_days) * DAY;
        if newest.is_some_and(|newest| now - newest.time < pause) {
            return Ok(None);
        }
        let had_failed = backups.has_failed();
        let result = self.back_up(backups, now);
        if backups.has_failed() && !had_failed {
            self.report_failed_backup()?;
        }
        result.map(Some)
    }

    fn report_failed_backup(&self) -> Result<()> {
        let settings = self.settings();
        let Some(channel) = settings.moderator_channel else {
            return Ok(());
        };
        let text = settings.language.text(
            "⚠️ Die automatische Sicherung hat nicht funktioniert. Ein Administrator sieht unter `/westmarch` → **Sicherungen**, was zu tun ist.",
            "⚠️ The automatic backup did not work. An administrator can see what to do under `/westmarch` → **Backups**.",
        );
        let task = Task::Post {
            channel,
            text: text.into(),
        };
        self.db.write(|tx| enqueue(tx, task))
    }
}
