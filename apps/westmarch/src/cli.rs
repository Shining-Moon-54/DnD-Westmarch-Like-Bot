//! Command line definition only; the work happens in the other modules.
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(version, about = "DnD Westmarch Like Bot — Core alpha")]
pub struct Cli {
    #[arg(long, global = true, default_value = "./westmarch-data")]
    pub data_dir: PathBuf,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    /// Create the first-run configuration without overwriting existing files.
    Init,
    /// Validate Discord credentials and save them in an encrypted vault.
    Setup,
    /// Launch the temporary local first-run web assistant.
    SetupWeb(SetupWebArgs),
    /// Connect to Discord using the configured guild.
    Run,
    /// Inspect local configuration and module state, without revealing secrets.
    Doctor {
        #[arg(long)]
        online: bool,
    },
    /// Install the newest version from GitHub. Stop the bot first.
    Update(UpdateArgs),
    /// Manage separately distributed declarative modules.
    Module {
        #[command(subcommand)]
        command: ModuleCommand,
    },
    /// Choose the provider for the optional AI.
    Ai {
        #[command(subcommand)]
        command: AiCommand,
    },
    /// Copy everything for a test server. The copy cannot write on the real
    /// server or to its people. Stop the bot first.
    TestCopy {
        /// New folder for the copy.
        folder: PathBuf,
        /// ID of the test server.
        #[arg(long)]
        guild_id: Option<u64>,
    },
    /// Back up, restore or move the community data. Stop the bot first.
    Data {
        #[command(subcommand)]
        command: DataCommand,
    },
}

#[derive(clap::Args)]
pub struct UpdateArgs {
    /// Only show whether there is a newer version.
    #[arg(long)]
    pub check: bool,
    /// Do not ask before installing.
    #[arg(long, conflicts_with = "check")]
    pub yes: bool,
    /// Go back to the version before the last update.
    #[arg(long, conflicts_with_all = ["check", "yes"])]
    pub undo: bool,
}

#[derive(Subcommand)]
pub enum AiCommand {
    /// Test a provider and save it encrypted. Asks for the key, or takes it
    /// from WESTMARCH_AI_KEY.
    Setup {
        /// For example https://api.openai.com/v1 or http://localhost:11434/v1
        #[arg(long)]
        address: Option<String>,
        #[arg(long)]
        model: Option<String>,
    },
    /// Delete the provider and its key.
    Remove,
}

#[derive(Subcommand)]
pub enum DataCommand {
    /// Write all community data into a new file (JSON Lines).
    Export { file: PathBuf },
    /// Load an export into an instance without community data.
    Import { file: PathBuf },
    /// Save the community data, maps, modules and configuration in the folder
    /// for backups, or in WESTMARCH_BACKUP_DIR.
    Backup,
    /// Go back to a backup; the current data is backed up before. Without a
    /// name, the available ones are listed.
    Restore {
        /// Name from the list, or path of the folder of one backup.
        backup: Option<PathBuf>,
    },
    /// Move the community data to a PostgreSQL server. Asks for the address,
    /// or takes it from WESTMARCH_DATABASE_URL.
    ToPostgres {
        /// Use the data that is already on the server instead of copying ours.
        #[arg(long)]
        existing: bool,
    },
    /// Move the community data from the PostgreSQL server back into a file.
    ToFile,
    /// Compare the images of all maps with their checksums.
    CheckMaps,
}

#[derive(clap::Args, Default)]
pub struct SetupWebArgs {
    /// Reachable from the home network, encrypted with a certificate that is
    /// made for this setup only. Asks if there are several private addresses.
    #[arg(long, conflicts_with_all = ["tls_cert", "tls_key"])]
    pub lan: bool,
    /// Bind to a local IP; non-loopback requires --lan or TLS files.
    #[arg(long)]
    pub bind: Option<std::net::IpAddr>,
    /// Preferred port (default 8088). If it is unavailable, a simple fallback
    /// port such as 4040 or 5050 is used and shown.
    #[arg(long)]
    pub port: Option<u16>,
    #[arg(long, requires = "tls_key")]
    pub tls_cert: Option<PathBuf>,
    #[arg(long, requires = "tls_cert")]
    pub tls_key: Option<PathBuf>,
}

#[derive(Subcommand)]
pub enum ModuleCommand {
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
