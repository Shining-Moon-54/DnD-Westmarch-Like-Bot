//! Diagnostics for operators. Output never contains secrets.
use crate::{credentials, database, discord};
use anyhow::{bail, Result};
use westmarch_core::{
    config::Paths,
    modules::{ModuleState, ModuleStore},
    setup::{FileState, SetupState, SetupStatus},
    VERSION,
};

fn label(state: FileState) -> &'static str {
    match state {
        FileState::Missing => "missing / fehlt",
        FileState::Valid => "ok",
        FileState::Invalid => "DAMAGED / BESCHÄDIGT",
    }
}

/// Fails for damaged or half-finished instances, so scripts can rely on the
/// exit code. A new instance is not an error.
pub async fn run(paths: &Paths, online: bool) -> Result<()> {
    println!("Westmarch {VERSION}\nData: {}", paths.root.display());
    let status = SetupStatus::inspect(paths);
    println!("Bootstrap (bootstrap.toml): {}", label(status.bootstrap));
    println!("Runtime (runtime.toml): {}", label(status.runtime));
    println!("Vault (credentials.toml): {}", label(status.vault));
    let place = if paths.server().exists() {
        "PostgreSQL (database.toml)"
    } else {
        "local file / lokale Datei (westmarch.redb)"
    };
    println!("Community data / Gemeinschaftsdaten: {place}");
    let ai = if paths.ai().exists() {
        "ai.toml"
    } else {
        "–"
    };
    println!("AI provider / KI-Anbieter: {ai}");

    // Report the setup problem first; it matters more than a module problem.
    let modules = print_modules(paths);
    match status.state() {
        SetupState::Complete => println!("Setup: complete / vollständig"),
        SetupState::Fresh => println!("Setup: not configured yet / noch nicht eingerichtet. Run 'westmarch setup'."),
        SetupState::Interrupted => bail!("Setup was interrupted / Einrichtung wurde unterbrochen. Run 'westmarch setup' again with the same data; valid files are kept."),
        SetupState::Damaged => bail!("Damaged configuration / Konfiguration beschädigt. Restore the file marked above from a backup, or move it to a safe place and run 'westmarch setup' again."),
    }
    modules?;

    if online {
        let config = paths.load_runtime()?;
        let secrets = credentials::unlock(paths)?;
        let server = discord::verify(&secrets.token, config.guild_id).await?;
        println!("Discord authentication and guild access OK: {server}");
        if let Some(address) = secrets.database {
            tokio::task::spawn_blocking(move || database::view(&address)).await??;
            println!("PostgreSQL: ok");
        }
    }
    Ok(())
}

fn print_modules(paths: &Paths) -> Result<()> {
    let modules = match ModuleStore::new(paths.clone()).list() {
        Ok(modules) => modules,
        Err(error) => {
            println!("Modules (modules.json): DAMAGED / BESCHÄDIGT");
            return Err(error.context("Module registry unusable / Modulregister unbrauchbar"));
        }
    };
    let count = |state| modules.iter().filter(|m| m.state() == state).count();
    println!(
        "Modules: {} installed, {} enabled, {} incompatible",
        modules.len(),
        count(ModuleState::Enabled),
        count(ModuleState::Incompatible)
    );
    Ok(())
}
