//! Terminal setup and access to the encrypted credential vault.
use crate::discord;
use anyhow::{anyhow, bail, Result};
use std::io::{self, Write};
use westmarch_core::{
    config::Paths,
    guild::Guild,
    settings::Feature,
    setup::{persist, FileState, SetupData, SetupState, SetupStatus},
    vault::Vault,
};
use zeroize::Zeroizing;

/// Ask for the vault passphrase, or take it from the service environment.
fn passphrase(new: bool) -> Result<Zeroizing<String>> {
    if let Ok(value) = std::env::var("WESTMARCH_VAULT_PASSWORD") {
        return Ok(Zeroizing::new(value));
    }
    let hidden = |label| rpassword::prompt_password(label).map(Zeroizing::new);
    let value = hidden("Vault passphrase / Tresor-Passphrase: ")?;
    if new && *value != *hidden("Repeat / Wiederholen: ")? {
        bail!("Passphrases do not match");
    }
    Ok(value)
}

pub fn prompt(line: &str) -> Result<String> {
    print!("{line}");
    io::stdout().flush()?;
    let mut value = String::new();
    io::stdin().read_line(&mut value)?;
    Ok(value.trim().to_owned())
}

/// Everything that is saved encrypted, all with the same passphrase.
pub struct Secrets {
    pub token: Zeroizing<String>,
    /// Address of the PostgreSQL server, if the data is there.
    pub database: Option<Zeroizing<String>>,
    pub passphrase: Zeroizing<String>,
}

pub fn unlock(paths: &Paths) -> Result<Secrets> {
    let passphrase = passphrase(false)?;
    let token = Vault::load(&paths.vault())?.decrypt(&passphrase)?;
    let database = if paths.server().exists() {
        Some(Vault::load(&paths.server())?.decrypt(&passphrase)?)
    } else {
        None
    };
    Ok(Secrets {
        token,
        database,
        passphrase,
    })
}

/// Ask for the address of a PostgreSQL server. It contains a password.
pub fn ask_database() -> Result<Zeroizing<String>> {
    if let Ok(value) = std::env::var("WESTMARCH_DATABASE_URL") {
        return Ok(Zeroizing::new(value));
    }
    println!("postgresql://NAME:PASSWORD@HOST/DATABASE");
    let typed =
        rpassword::prompt_password("Address, stays invisible / Adresse, bleibt unsichtbar: ")?;
    Ok(Zeroizing::new(typed))
}

/// Make sure only one setup runs and that there is something left to set up.
/// Keep the returned file open for as long as the setup is running.
pub fn begin_setup(paths: &Paths) -> Result<(std::fs::File, SetupStatus)> {
    if paths.init()? {
        println!("Created / Erstellt: {}", paths.bootstrap().display());
    }
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(paths.root.join("setup.lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock)
        .map_err(|_| anyhow!("Another setup process is running"))?;

    let status = SetupStatus::inspect(paths);
    match status.state() {
        SetupState::Complete => {
            bail!("Setup already completed. Credential rotation is not available in this alpha.")
        }
        SetupState::Damaged => {
            bail!("Existing configuration is damaged; run 'westmarch doctor'. Nothing was changed.")
        }
        SetupState::Interrupted => println!(
            "Continuing an interrupted setup; use the same data as before. / Unterbrochene Einrichtung wird fortgesetzt; bitte dieselben Daten verwenden."
        ),
        SetupState::Fresh => {}
    }
    Ok((lock, status))
}

/// Check the credentials with Discord, then save them and the chosen features.
pub async fn verify_and_save(paths: &Paths, data: SetupData, features: Vec<Feature>) -> Result<()> {
    data.validate()?;
    let server = discord::verify(&data.token, data.guild_id).await?;
    println!("Verified Discord server / Discord-Server geprüft: {server}");

    // NOTE: From here on nothing may cancel the operation halfway, so it runs
    // as one blocking task without a timeout.
    let paths = paths.clone();
    let chosen = tokio::task::spawn_blocking(move || {
        persist(&paths, &data)?;
        anyhow::Ok(save_features(&paths, features))
    });
    // The bot works without them, so this must not look like a failed setup.
    if chosen.await??.is_err() {
        eprintln!("Features could not be switched on; do it in Discord. / Funktionen konnten nicht eingeschaltet werden; bitte in Discord nachholen.");
    }

    println!("Setup complete / Einrichtung abgeschlossen. Start: westmarch run");
    println!(
        "Plaintext field cleared. Old copies or backups must be protected or removed separately."
    );
    Ok(())
}

fn save_features(paths: &Paths, features: Vec<Feature>) -> Result<()> {
    if features.is_empty() {
        return Ok(());
    }
    // Only after repairing a damaged instance. A local database would be ignored.
    if paths.server().exists() {
        bail!("The data is on a server");
    }
    Guild::open(&paths.database())?.choose_features(features)
}

/// Unknown names are refused, so that a typing mistake is noticed.
fn parse_features(text: &str) -> Result<Vec<Feature>> {
    text.split([',', ' '])
        .filter(|name| !name.is_empty())
        .map(|name| {
            let mut all = Feature::OPTIONAL.into_iter();
            all.find(|f| f.id().eq_ignore_ascii_case(name))
                .ok_or_else(|| anyhow!("Unknown feature / Unbekannte Funktion: {name}"))
        })
        .collect()
}

fn ask_features() -> Result<Vec<Feature>> {
    let names = Feature::OPTIONAL.map(Feature::id).join(", ");
    println!("Optional features / Optionale Funktionen: {names}");
    loop {
        let typed = prompt("Switch on, separated by commas; empty for none / Einschalten, mit Komma getrennt; leer für keine: ")?;
        match parse_features(&typed) {
            Ok(features) => return Ok(features),
            Err(error) => println!("{error}"),
        }
    }
}

/// Interactive setup in the terminal. Asks only for values not yet known.
pub async fn setup(paths: &Paths) -> Result<()> {
    let (_lock, status) = begin_setup(paths)?;
    let mut language = Default::default();
    let mut guild = String::new();
    let mut file_token = Zeroizing::new(String::new());
    if status.bootstrap == FileState::Valid {
        let bootstrap = paths.load_bootstrap()?;
        language = bootstrap.language;
        guild = bootstrap.guild_id.trim().to_owned();
        file_token = Zeroizing::new(Zeroizing::new(bootstrap.bot_token).trim().to_owned());
    }
    if status.runtime == FileState::Valid {
        guild = paths.load_runtime()?.guild_id.to_string();
    }

    let has_vault = status.vault == FileState::Valid;
    let (token, passphrase) = if !file_token.is_empty() {
        (file_token, passphrase(!has_vault)?)
    } else if has_vault {
        // The token was already saved before the interruption.
        let passphrase = passphrase(false)?;
        let token = Vault::load(&paths.vault())?.decrypt(&passphrase)?;
        (token, passphrase)
    } else {
        let typed = Zeroizing::new(rpassword::prompt_password("Discord bot token: ")?);
        let token = Zeroizing::new(typed.trim().to_owned());
        (token, passphrase(true)?)
    };
    if guild.is_empty() {
        guild = prompt("Discord server ID / Server-ID: ")?;
    }
    let data = SetupData {
        language,
        guild_id: guild.parse().map_err(|_| anyhow!("Invalid server ID"))?,
        token,
        passphrase,
    };
    verify_and_save(paths, data, ask_features()?).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_features_are_understood() {
        let chosen = parse_features("shop, Maps").unwrap();
        assert_eq!(chosen, [Feature::Shop, Feature::Maps]);
        assert!(parse_features("").unwrap().is_empty());
        // Always on, so there is nothing to choose.
        assert!(parse_features("quests").is_err());
    }

    #[test]
    fn chosen_features_bring_what_they_need() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        save_features(&paths, vec![Feature::Shop]).unwrap();
        let settings = Guild::open(&paths.database()).unwrap().settings();
        assert!(settings
            .features
            .iter()
            .eq(&[Feature::Economy, Feature::Shop]));
        assert!(settings.has(Feature::Characters));
    }
}
