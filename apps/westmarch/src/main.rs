//! Program entry point: parse the command line and hand over to one module.
//!
//! - `ai`           connection to the provider of the AI, and its setup
//! - `cli`          command line definition
//! - `credentials`  passphrase prompts, terminal setup, unlocking the vault
//! - `setup_web`    temporary setup website
//! - `lan`          access from the home network: address, certificate, redirect
//! - `doctor`       local and online diagnostics
//! - `module_cli`   install, update and remove modules
//! - `data_cli`     export and import the community data
//! - `database`     open the community data, as a file or on a server
//! - `update`       replace this program by a newer release
//! - `download`     fetch files from allowed addresses
//! - `discord`      the running bot
//! - `web`          website for administrators, part of the running bot
#![forbid(unsafe_code)]
mod ai;
mod cli;
mod credentials;
mod data_cli;
mod database;
mod discord;
mod doctor;
mod download;
mod lan;
mod module_cli;
mod setup_web;
mod update;
mod web;

use anyhow::{anyhow, bail, Context, Result};
use clap::Parser;
use cli::{Cli, Command, SetupWebArgs};
use discord::Panel;
use std::{path::PathBuf, sync::Arc};
use westmarch_core::{
    config::Paths, guild::Guild, modules::ModuleStore, programs::Programs, ORIGINAL, VERSION,
};

// NOTE: One thread on purpose. The bot mostly waits for Discord; passing work
// between threads doubled the CPU time per answer in our measurements. In
// return, slow or blocking code must go through `tokio::task::spawn_blocking`.
#[tokio::main(flavor = "current_thread")]
async fn main() {
    if let Err(error) = execute(Cli::parse()).await {
        // NOTE: Never add raw errors from Discord or configuration parsers to
        // the chain; they may quote a token.
        eprintln!("Error / Fehler: {error:#}");
        std::process::exit(1);
    }
}

async fn execute(cli: Cli) -> Result<()> {
    install_crypto_provider();
    let paths = Paths::new(cli.data_dir);
    let command = match cli.command {
        Some(command) => command,
        None if paths.runtime().exists() => Command::Run,
        None => Command::SetupWeb(setup_web_args_from_environment()?),
    };
    match command {
        Command::Init => init(&paths),
        Command::Setup => credentials::setup(&paths).await,
        Command::SetupWeb(args) => setup_web::run(paths, args).await,
        Command::Run => {
            require_instance(&paths)?;
            run_bot(&paths).await
        }
        Command::Doctor { online } => {
            require_instance(&paths)?;
            doctor::run(&paths, online).await
        }
        Command::Module { command } => {
            require_instance(&paths)?;
            module_cli::run(&ModuleStore::new(paths), command).await
        }
        Command::Ai { command } => {
            require_instance(&paths)?;
            ai::run(&paths, command).await
        }
        Command::Update(args) => {
            require_instance(&paths)?;
            update::run(&paths, args).await
        }
        Command::TestCopy { folder, guild_id } => {
            require_instance(&paths)?;
            data_cli::test_copy(&paths, folder, guild_id).await
        }
        Command::Data { command } => {
            require_instance(&paths)?;
            tokio::task::spawn_blocking(move || data_cli::run(&paths, command)).await?
        }
    }
}

/// rustls needs one process-wide crypto provider before the first connection.
///
/// NOTE: rustls marks `ring` as deprecated only because it has no post-quantum
/// key exchange. The alternative (aws-lc-rs) needs more build tools on Windows
/// and ARM. Revisit this when rustls announces the removal.
#[allow(deprecated)]
fn install_crypto_provider() {
    // An error only means that a provider is already installed.
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Settings for starting without a subcommand, e.g. by double click or service.
fn setup_web_args_from_environment() -> Result<SetupWebArgs> {
    let port = std::env::var("WESTMARCH_SETUP_PORT")
        .ok()
        .map(|value| value.trim().parse())
        .transpose()
        .map_err(|_| anyhow!("WESTMARCH_SETUP_PORT is not a valid port"))?;
    let file = |name| std::env::var_os(name).map(PathBuf::from);
    Ok(SetupWebArgs {
        lan: false,
        bind: None,
        port,
        tls_cert: file("WESTMARCH_SETUP_TLS_CERT"),
        tls_key: file("WESTMARCH_SETUP_TLS_KEY"),
    })
}

fn init(paths: &Paths) -> Result<()> {
    if paths.init()? {
        println!("Created / Erstellt: {}", paths.bootstrap().display());
    }
    println!("DnD Westmarch Like Bot {VERSION}\nOriginal: {ORIGINAL}");
    println!("Edit the generated bootstrap.toml or enter credentials interactively with 'westmarch setup'.");
    Ok(())
}

/// A mistyped `--data-dir` must be reported, not silently created.
fn require_instance(paths: &Paths) -> Result<()> {
    if !paths.root.is_dir() {
        bail!(
            "Data directory not found / Datenverzeichnis nicht gefunden: {}. Check --data-dir or run 'westmarch init'.",
            paths.root.display()
        );
    }
    Ok(())
}

async fn run_bot(paths: &Paths) -> Result<()> {
    let config = paths
        .load_runtime()
        .context("Setup required; run 'westmarch setup' or 'westmarch doctor'")?;
    let secrets = credentials::unlock(paths)?;
    let ai = ai::Provider::load(paths, &secrets.passphrase)?;
    let modules = ModuleStore::new(paths.clone());
    let programs = Programs::new(paths.clone())?;
    // NOTE: The library for PostgreSQL waits by itself, which is not possible
    // on the thread of the event loop.
    let data = paths.clone();
    let community = tokio::task::spawn_blocking(move || {
        let database = database::open(&data, secrets.database.as_ref().map(|a| a.as_str()))?;
        let community = Guild::new(database, data.maps())?;
        community.set_language(config.language)?;
        community.set_test(config.test)?;
        anyhow::Ok(Arc::new(community))
    });
    let community = community.await??;
    let panel = Panel {
        lang: config.language,
        modules,
        community,
        programs,
        logins: web::Logins::default(),
        ai,
        plans: Default::default(),
        backups: data_cli::backups(paths),
        new_version: Default::default(),
    };
    discord::run(&secrets.token, config.guild_id, panel).await
}

/// Completes on Ctrl+C, or when a Linux service manager or container stops us.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
