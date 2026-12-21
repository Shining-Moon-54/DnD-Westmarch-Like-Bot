#![forbid(unsafe_code)]
mod discord;
mod setup_web;

use anyhow::{anyhow, bail, Result};
use clap::{Parser, Subcommand};
use std::{
    io::{self, Read, Write},
    path::PathBuf,
};
use westmarch_core::{
    config::{atomic_write, read_text_limit, Bootstrap, Language, Paths, RuntimeConfig},
    modules::{ModuleStore, MAX_PACKAGE_BYTES},
    vault::Vault,
    ORIGINAL, VERSION,
};
use zeroize::Zeroizing;

#[derive(Parser)]
#[command(version, about = "DnD Westmarch Like Bot — Core alpha")]
struct Cli {
    #[arg(long, global = true, default_value = "./westmarch-data")]
    data_dir: PathBuf,
    #[command(subcommand)]
    command: Option<Command>,
}
#[derive(Subcommand)]
enum Command {
    /// Create the first-run configuration without overwriting existing files.
    Init,
    /// Validate Discord credentials and save them in an encrypted vault.
    Setup,
    /// Launch the temporary local first-run web assistant.
    SetupWeb {
        /// Bind to a local IP; non-loopback requires TLS.
        #[arg(long)]
        bind: Option<std::net::IpAddr>,
        #[arg(long, default_value_t = 8088)]
        port: u16,
        #[arg(long, requires = "tls_key")]
        tls_cert: Option<PathBuf>,
        #[arg(long, requires = "tls_cert")]
        tls_key: Option<PathBuf>,
    },
    /// Connect to Discord using the configured guild.
    Run,
    /// Inspect local configuration and module state, without revealing secrets.
    Doctor {
        #[arg(long)]
        online: bool,
    },
    /// Manage separately distributed declarative modules.
    Module {
        #[command(subcommand)]
        command: ModuleCommand,
    },
}

#[derive(Subcommand)]
enum ModuleCommand {
    List,
    Install {
        file: PathBuf,
        #[arg(long)]
        sha256: String,
    },
    Download {
        url: String,
        #[arg(long)]
        sha256: String,
    },
    /// Update a disabled module from a verified local package.
    Update {
        id: String,
        file: PathBuf,
        #[arg(long)]
        sha256: String,
    },
    /// Download a verified update for a disabled module over HTTPS.
    UpdateDownload {
        id: String,
        url: String,
        #[arg(long)]
        sha256: String,
    },
    /// Remove a disabled panel module without removing dependent modules.
    Remove {
        id: String,
    },
    Enable {
        id: String,
    },
    Disable {
        id: String,
    },
}

fn password(new: bool) -> Result<Zeroizing<String>> {
    if let Ok(p) = std::env::var("WESTMARCH_VAULT_PASSWORD") {
        return Ok(Zeroizing::new(p));
    }
    let p = Zeroizing::new(rpassword::prompt_password(
        "Vault passphrase / Tresor-Passphrase: ",
    )?);
    if new {
        let confirm = Zeroizing::new(rpassword::prompt_password("Repeat / Wiederholen: ")?);
        if *p != *confirm {
            bail!("Passphrases do not match");
        }
    }
    Ok(p)
}

fn prompt(line: &str) -> Result<String> {
    print!("{line}");
    io::stdout().flush()?;
    let mut value = String::new();
    io::stdin().read_line(&mut value)?;
    Ok(value.trim().to_owned())
}

fn unlock(paths: &Paths) -> Result<Zeroizing<String>> {
    let vault: Vault = toml::from_str(&read_text_limit(&paths.vault(), 16_384)?)
        .map_err(|_| anyhow!("Invalid credential vault"))?;
    vault.decrypt(&password(false)?)
}

fn setup_lock(paths: &Paths) -> Result<std::fs::File> {
    use fs2::FileExt;
    paths.init()?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(paths.root.join("setup.lock"))?;
    FileExt::try_lock_exclusive(&file).map_err(|_| anyhow!("Another setup process is running"))?;
    if paths.runtime().exists() || paths.vault().exists() {
        bail!("Setup already completed or partially saved. Preserve the data directory; inspect it with 'doctor'. Credential rotation is not available in this alpha.");
    }
    Ok(file)
}

async fn setup(paths: &Paths) -> Result<()> {
    let _lock = setup_lock(paths)?;
    let mut setup = paths.load_bootstrap()?;
    let raw_token = Zeroizing::new(std::mem::take(&mut setup.bot_token));
    let token = if !raw_token.trim().is_empty() {
        Zeroizing::new(raw_token.trim().to_owned())
    } else {
        Zeroizing::new(
            rpassword::prompt_password("Discord bot token: ")?
                .trim()
                .to_owned(),
        )
    };
    let guild = if setup.guild_id.trim().is_empty() {
        prompt("Discord server ID / Server-ID: ")?
    } else {
        setup.guild_id.trim().to_owned()
    };
    let pass = password(true)?;
    save_setup(paths, setup.language, guild.trim(), &token, &pass).await
}

async fn save_setup(
    paths: &Paths,
    language: Language,
    guild: &str,
    token: &str,
    pass: &str,
) -> Result<()> {
    if paths.runtime().exists() || paths.vault().exists() {
        bail!("Setup already saved; run doctor");
    }
    let guild_id: u64 = guild.parse().map_err(|_| anyhow!("Invalid server ID"))?;
    if guild_id == 0 || token.is_empty() || token.len() > 4096 {
        bail!("Invalid server ID or token");
    }
    if token.chars().any(|c| c.is_whitespace() || c.is_control()) {
        bail!("Invalid bot token");
    }
    if pass.chars().count() < 12 {
        bail!("Vault passphrase must have at least 12 characters");
    }
    let (_, guild_name) = discord::verify(token, guild_id).await?;
    println!("Verified Discord server / Discord-Server geprüft: {guild_name}");
    let vault = Vault::encrypt(token, pass)?;
    if vault.decrypt(pass)?.as_str() != token {
        bail!("Vault verification failed");
    }
    let config = RuntimeConfig {
        schema_version: 1,
        guild_id,
        language,
    };
    config.validate()?;
    let clean_bootstrap = Bootstrap {
        language,
        guild_id: guild_id.to_string(),
        bot_token: String::new(),
    };
    atomic_write(&paths.vault(), toml::to_string_pretty(&vault)?.as_bytes())?;
    // Verify the exact persisted envelope before removing the plaintext field.
    let saved: Vault = toml::from_str(&read_text_limit(&paths.vault(), 16_384)?)
        .map_err(|_| anyhow!("Invalid saved vault"))?;
    if saved.decrypt(pass)?.as_str() != token {
        bail!("Saved vault verification failed");
    }
    atomic_write(
        &paths.runtime(),
        toml::to_string_pretty(&config)?.as_bytes(),
    )?;
    atomic_write(
        &paths.bootstrap(),
        toml::to_string_pretty(&clean_bootstrap)?.as_bytes(),
    )?;
    println!("Setup complete / Einrichtung abgeschlossen. Start: westmarch run");
    println!(
        "Plaintext field cleared. Old copies or backups must be protected or removed separately."
    );
    Ok(())
}

async fn download(url: &str) -> Result<Vec<u8>> {
    // Network downloads are explicit local operator commands, not Discord interactions.
    let parsed = reqwest::Url::parse(url).map_err(|_| anyhow!("Invalid URL"))?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        bail!("Use an HTTPS URL without embedded credentials");
    }
    let mut builder = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(30));
    // Respect an explicitly configured local CA bundle (e.g. managed networks).
    // We never disable certificate or hostname verification.
    if let Some(path) = std::env::var_os("SSL_CERT_FILE") {
        let pem = read_text_limit(std::path::Path::new(&path), 4 * 1024 * 1024)
            .map_err(|_| anyhow!("Cannot read configured SSL_CERT_FILE"))?;
        let certificates = reqwest::Certificate::from_pem_bundle(pem.as_bytes())
            .map_err(|_| anyhow!("Invalid CA certificate bundle in SSL_CERT_FILE"))?;
        if certificates.is_empty() {
            bail!("No CA certificates in SSL_CERT_FILE");
        }
        for certificate in certificates {
            builder = builder.add_root_certificate(certificate);
        }
    }
    let client = builder.build()?;
    let mut response = client
        .get(parsed)
        .send()
        .await
        .map_err(|_| anyhow!("Download failed"))?;
    if !response.status().is_success() {
        bail!("Download returned HTTP {}", response.status());
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_PACKAGE_BYTES as u64)
    {
        bail!("Module too large");
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow!("Download interrupted"))?
    {
        if bytes.len() + chunk.len() > MAX_PACKAGE_BYTES {
            bail!("Module too large");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn read_package(file: PathBuf) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    std::fs::File::open(file)?
        .take((MAX_PACKAGE_BYTES + 1) as u64)
        .read_to_end(&mut raw)?;
    Ok(raw)
}

async fn module_command(store: &ModuleStore, command: ModuleCommand) -> Result<()> {
    match command {
        ModuleCommand::List => {
            let modules = store.list()?;
            if modules.is_empty() {
                println!("No installed modules / Keine installierten Module");
            }
            for m in modules {
                println!(
                    "{} {} {}",
                    m.package.id,
                    m.package.version,
                    if m.enabled { "enabled" } else { "disabled" }
                );
            }
        }
        ModuleCommand::Install { file, sha256 } => {
            let m = store.install(&read_package(file)?, &sha256)?;
            println!(
                "Installed disabled / Deaktiviert installiert: {}",
                m.package.id
            );
        }
        ModuleCommand::Download { url, sha256 } => {
            let raw = download(&url).await?;
            let m = store.install(&raw, &sha256)?;
            println!(
                "Installed disabled / Deaktiviert installiert: {}",
                m.package.id
            );
        }
        ModuleCommand::Update { id, file, sha256 } => {
            let m = store.update(&id, &read_package(file)?, &sha256)?;
            println!(
                "Updated disabled / Deaktiviert aktualisiert: {} {}",
                m.package.id, m.package.version
            );
        }
        ModuleCommand::UpdateDownload { id, url, sha256 } => {
            let raw = download(&url).await?;
            let m = store.update(&id, &raw, &sha256)?;
            println!(
                "Updated disabled / Deaktiviert aktualisiert: {} {}",
                m.package.id, m.package.version
            );
        }
        ModuleCommand::Remove { id } => {
            store.remove(&id)?;
            println!("Removed / Entfernt: {id}");
        }
        ModuleCommand::Enable { id } => {
            store.set_enabled(&id, true)?;
            println!("Enabled: {id}");
        }
        ModuleCommand::Disable { id } => {
            store.set_enabled(&id, false)?;
            println!("Disabled: {id}");
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    if let Err(error) = execute(Cli::parse()).await {
        // Errors from Discord/secret parsers are sanitized at their boundaries.
        eprintln!("Error / Fehler: {error:#}");
        std::process::exit(1);
    }
}

async fn execute(cli: Cli) -> Result<()> {
    let paths = Paths::new(cli.data_dir);
    let created = paths.init()?;
    let modules = ModuleStore::new(paths.clone());
    if created {
        println!("Created / Erstellt: {}", paths.bootstrap().display());
    }
    let command = cli.command.unwrap_or_else(|| {
        if paths.runtime().exists() {
            Command::Run
        } else {
            Command::SetupWeb {
                bind: None,
                port: 8088,
                tls_cert: std::env::var_os("WESTMARCH_SETUP_TLS_CERT").map(PathBuf::from),
                tls_key: std::env::var_os("WESTMARCH_SETUP_TLS_KEY").map(PathBuf::from),
            }
        }
    });
    match command {
        Command::Init => {
            println!("DnD Westmarch Like Bot {VERSION}\nOriginal: {ORIGINAL}");
            println!("Edit the generated bootstrap.toml or enter credentials interactively with 'westmarch setup'.");
        }
        Command::Setup => setup(&paths).await?,
        Command::SetupWeb {
            bind,
            port,
            tls_cert,
            tls_key,
        } => {
            setup_web::run(paths, bind, port, tls_cert, tls_key).await?;
        }
        Command::Run => {
            let config = paths.load_runtime().map_err(|_| anyhow!("Setup required or runtime config invalid. Run 'westmarch setup' or 'westmarch doctor'."))?;
            let token = unlock(&paths)?;
            discord::run(&token, config.guild_id, config.language, modules).await?;
        }
        Command::Doctor { online } => {
            println!("Westmarch {VERSION}\nData: {}", paths.root.display());
            println!(
                "Bootstrap: {}; runtime: {}; encrypted vault: {}",
                paths.bootstrap().exists(),
                paths.runtime().exists(),
                paths.vault().exists()
            );
            let items = modules.list()?;
            println!(
                "Modules: {} installed, {} enabled",
                items.len(),
                items.iter().filter(|m| m.enabled).count()
            );
            if paths.runtime().exists() {
                let config = paths.load_runtime()?;
                println!("Guild: {}; runtime validated", config.guild_id);
            }
            if online {
                let config = paths.load_runtime()?;
                let token = unlock(&paths)?;
                let (_, name) = discord::verify(&token, config.guild_id).await?;
                println!("Discord authentication and guild access OK: {name}");
            }
        }
        Command::Module { command } => module_command(&modules, command).await?,
    }
    Ok(())
}
