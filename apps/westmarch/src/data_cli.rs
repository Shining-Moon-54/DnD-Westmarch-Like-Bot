//! `westmarch data ...`: backup and move of the community data.
use crate::cli::DataCommand;
use anyhow::{ensure, Context, Result};
use std::io::Write;
use westmarch_core::{config::Paths, store::Database, tiles};

pub fn run(paths: &Paths, command: DataCommand) -> Result<()> {
    match command {
        DataCommand::Export { file } => {
            // Opening would create an empty database.
            ensure!(
                paths.database().exists(),
                "There is no database yet / Es gibt noch keine Datenbank"
            );
            let data = Database::open(&paths.database())?.export()?;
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
            let records = Database::open(&paths.database())?.import(&data)?;
            println!("Imported records / Importierte Einträge: {records}");
        }
        DataCommand::CheckMaps => {
            let tiles = tiles::check(&paths.maps())?;
            println!("Map tiles without errors / Kartenkacheln ohne Fehler: {tiles}");
        }
    }
    Ok(())
}
