//! Terminal setup and access to the encrypted credential vault.
use crate::discord;
use anyhow::{anyhow, bail, Result};
use std::io::{self, Write};
use westmarch_core::{
    config::Paths,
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

fn prompt(line: &str) -> Result<String> {
    print!("{line}");
    io::stdout().flush()?;
    let mut value = String::new();
    io::stdin().read_line(&mut value)?;
    Ok(value.trim().to_owned())
}

/// Decrypt the bot token.
pub fn unlock(paths: &Paths) -> Result<Zeroizing<String>> {
    Vault::load(&paths.vault())?.decrypt(&passphrase(false)?)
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

/// Check the credentials with Discord, then save them.
pub async fn verify_and_save(paths: &Paths, data: SetupData) -> Result<()> {
    data.validate()?;
    let server = discord::verify(&data.token, data.guild_id).await?;
    println!("Verified Discord server / Discord-Server geprüft: {server}");

    // NOTE: From here on nothing may cancel the operation halfway, so it runs
    // as one blocking task without a timeout.
    let paths = paths.clone();
    tokio::task::spawn_blocking(move || persist(&paths, &data)).await??;

    println!("Setup complete / Einrichtung abgeschlossen. Start: westmarch run");
    println!(
        "Plaintext field cleared. Old copies or backups must be protected or removed separately."
    );
    Ok(())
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
    verify_and_save(paths, data).await
}
