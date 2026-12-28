//! `westmarch data ...`: backup and move of the community data.
use crate::{cli::DataCommand, credentials, database};
use anyhow::{ensure, Context, Result};
use std::{
    io::Write,
    path::{Path, PathBuf},
};
use westmarch_core::{
    backups::{Backups, Saved},
    config::{atomic_write, Paths},
    guild::now,
    store::Database,
    tiles,
    vault::Vault,
};
use zeroize::Zeroizing;

pub fn run(paths: &Paths, command: DataCommand) -> Result<()> {
    match command {
        DataCommand::Export { file } => {
            let data = existing(paths)?.export()?;
            // NOTE: `create_new` never overwrites an older backup.
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            // The export contains personal data, so only the owner may read it.
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut output = options
                .open(&file)
                .context("Cannot create the file; it must not exist yet")?;
            output.write_all(&data)?;
            output.sync_all()?;
            println!("Exported / Exportiert: {}", file.display());
        }
        DataCommand::Import { file } => {
            let data = std::fs::read(file).context("Cannot read the export file")?;
            let address = address(paths)?;
            let records =
                database::open(paths, address.as_ref().map(|a| a.as_str()))?.import(&data)?;
            println!("Imported records / Importierte Einträge: {records}");
        }
        DataCommand::Backup => {
            let saved = backups(paths).create(&existing(paths)?, now())?;
            report(&saved);
        }
        DataCommand::Restore { backup: None } => {
            let backups = backups(paths);
            println!("{}", backups.folder().display());
            for backup in backups.list()? {
                println!("{}", backup.name);
            }
        }
        DataCommand::Restore {
            backup: Some(backup),
        } => restore(paths, &backup)?,
        DataCommand::ToPostgres { existing } => to_postgres(paths, existing)?,
        DataCommand::ToFile => to_file(paths)?,
        DataCommand::CheckMaps => {
            let tiles = tiles::check(&paths.maps())?;
            println!("Map tiles without errors / Kartenkacheln ohne Fehler: {tiles}");
        }
    }
    Ok(())
}

/// Before an update. Without data there is nothing to do.
pub fn back_up(paths: &Paths) -> Result<()> {
    if paths.server().exists() || paths.database().exists() {
        let database = existing(paths)?;
        report(&backups(paths).create(&database, now())?);
    }
    Ok(())
}

/// Where backups are. The operator can choose another disk.
pub fn backups(paths: &Paths) -> Backups {
    let folder = std::env::var_os("WESTMARCH_BACKUP_DIR").filter(|folder| !folder.is_empty());
    Backups::new(paths.clone(), folder.map(PathBuf::from))
}

fn report(saved: &Saved) {
    println!("Backup / Sicherung: {}", saved.backup.name);
    if saved.missing_maps > 0 {
        println!(
            "Map images missing on the disk / Fehlende Kartenbilder: {}",
            saved.missing_maps
        );
    }
}

fn restore(paths: &Paths, backup: &Path) -> Result<()> {
    let backups = backups(paths);
    // A name from the list, or a folder anywhere, for example on a USB stick.
    let named = backups.folder().join(backup);
    let backup = if named.is_dir() {
        named
    } else {
        backup.to_owned()
    };
    ensure!(
        backup.is_dir(),
        "There is no such backup / Diese Sicherung gibt es nicht"
    );
    if backups.is_new_instance() {
        backups.restore_configuration(&backup)?;
        println!("Configuration and modules restored / Konfiguration und Module wiederhergestellt");
    }
    let has_data = paths.server().exists() || paths.database().exists();
    let address = address(paths)?;
    let database = database::open(paths, address.as_ref().map(|a| a.as_str()))?;
    if has_data {
        // So that restoring can be undone, too.
        report(&backups.create(&database, now())?);
    }
    let records = backups.restore(&database, &backup)?;
    println!("Restored records / Wiederhergestellte Einträge: {records}");
    Ok(())
}

/// Address of the server, if the data is there. Asks for the passphrase.
fn address(paths: &Paths) -> Result<Option<Zeroizing<String>>> {
    if !paths.server().exists() {
        return Ok(None);
    }
    Ok(credentials::unlock(paths)?.database)
}

/// The data for reading only.
fn existing(paths: &Paths) -> Result<Database> {
    if let Some(address) = address(paths)? {
        return database::view(&address);
    }
    // Opening would create an empty database.
    ensure!(
        paths.database().exists(),
        "There is no database yet / Es gibt noch keine Datenbank"
    );
    Database::open(&paths.database())
}

/// Copy everything and compare the result. NOTE: Nothing may change at the
/// source meanwhile, so it stays open until the end.
fn copy(from: &Database, to: &Database) -> Result<()> {
    let data = from.export()?;
    let records = to.import(&data)?;
    ensure!(to.export()? == data, "The copy differs from the original");
    println!("Copied records / Kopierte Einträge: {records}");
    Ok(())
}

/// NOTE: `database.toml` is written last, because it decides which data counts.
/// After an interruption before that, everything is as it was.
fn to_postgres(paths: &Paths, use_existing: bool) -> Result<()> {
    ensure!(
        !paths.server().exists(),
        "The data is already on a server / Die Daten sind bereits auf einem Server"
    );
    // Also checks the passphrase before anything is copied.
    let secrets = credentials::unlock(paths)?;
    let address = credentials::ask_database()?;
    let has_file = paths.database().exists();
    if use_existing {
        database::open(paths, Some(address.as_str()))?;
    } else {
        let file = Database::open(&paths.database())?;
        copy(&file, &database::open(paths, Some(address.as_str()))?)?;
        // What really is on the server, not only in our memory.
        let saved = database::view(&address)?.export()?;
        ensure!(
            saved == file.export()?,
            "The copy differs from the original"
        );
    }
    let vault = Vault::encrypt(&address, &secrets.passphrase)?;
    atomic_write(&paths.server(), toml::to_string_pretty(&vault)?.as_bytes())?;
    if has_file || !use_existing {
        // An older program version would otherwise go on with old data.
        let kept = set_aside(&paths.database())?;
        println!("Old file / Alte Datei: {}", kept.display());
    }
    println!("The community data is on the server now. / Die Gemeinschaftsdaten liegen jetzt auf dem Server.");
    Ok(())
}

fn to_file(paths: &Paths) -> Result<()> {
    let address = address(paths)?
        .context("The data is already in a file / Die Daten liegen bereits in einer Datei")?;
    // Taking over keeps a running bot from changing anything from now on.
    let server = database::open(paths, Some(address.as_str()))?;
    let new = paths.root.join("westmarch-new.redb");
    if new.exists() {
        // Left over from an interrupted attempt; it was never used.
        std::fs::remove_file(&new)?;
    }
    copy(&server, &Database::open(&new)?)?;
    if paths.database().exists() {
        set_aside(&paths.database())?;
    }
    std::fs::rename(&new, paths.database())?;
    std::fs::remove_file(paths.server())?;
    println!("The community data is in a file now; the copy on the server stays. / Die Gemeinschaftsdaten liegen jetzt in einer Datei; die Kopie auf dem Server bleibt: {}", paths.database().display());
    Ok(())
}

/// Rename a database that is no longer used. Never replaces another file.
fn set_aside(file: &Path) -> Result<PathBuf> {
    let free = (1..)
        .map(|number| file.with_file_name(format!("westmarch-old-{number}.redb")))
        .find(|path| !path.exists());
    let kept = free.context("No free name")?;
    std::fs::rename(file, &kept)?;
    Ok(kept)
}
