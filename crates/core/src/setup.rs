//! First-run setup: detect how far it got and finish it safely.
//!
//! Files are written in a fixed order, each one atomically:
//!   1. `credentials.toml`  encrypted token
//!   2. `runtime.toml`      server ID and language
//!   3. `bootstrap.toml`    plaintext token field cleared
//!
//! NOTE: Keep this order. The plaintext token may only disappear after the
//! encrypted copy has been read back successfully. After an interruption at any
//! point, running setup again with the same data completes the missing steps.
use crate::{
    config::{atomic_write, Bootstrap, Language, Paths, RuntimeConfig},
    vault::{Vault, MIN_PASSPHRASE_CHARS},
};
use anyhow::{bail, Result};
use std::path::Path;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileState {
    Missing,
    Valid,
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupState {
    /// Nothing has been configured yet.
    Fresh,
    /// Some steps are missing; run setup again to finish them.
    Interrupted,
    Complete,
    /// At least one file exists but cannot be used.
    Damaged,
}

/// Local setup status. Contains no secrets and is safe to print.
#[derive(Clone, Copy, Debug)]
pub struct SetupStatus {
    pub bootstrap: FileState,
    pub runtime: FileState,
    pub vault: FileState,
    /// The bootstrap file still contains a plaintext token.
    pub plaintext_token: bool,
}

impl SetupStatus {
    /// Inspect the files without changing anything or contacting Discord.
    pub fn inspect(paths: &Paths) -> Self {
        let bootstrap = paths.load_bootstrap();
        Self {
            plaintext_token: bootstrap
                .as_ref()
                .is_ok_and(|b| !b.bot_token.trim().is_empty()),
            bootstrap: file_state(&paths.bootstrap(), &bootstrap),
            runtime: file_state(&paths.runtime(), &paths.load_runtime()),
            vault: file_state(&paths.vault(), &Vault::load(&paths.vault())),
        }
    }

    pub fn state(&self) -> SetupState {
        use FileState::{Invalid, Missing, Valid};
        match (self.vault, self.runtime) {
            _ if self.bootstrap == Invalid => SetupState::Damaged,
            (Invalid, _) | (_, Invalid) => SetupState::Damaged,
            (Missing, Missing) => SetupState::Fresh,
            (Valid, Valid) if !self.plaintext_token => SetupState::Complete,
            _ => SetupState::Interrupted,
        }
    }
}

fn file_state<T>(path: &Path, loaded: &Result<T>) -> FileState {
    if loaded.is_ok() {
        return FileState::Valid;
    }
    // Only a file that is really absent counts as missing. No permission to
    // read it is a problem the operator must see.
    match path.try_exists() {
        Ok(false) => FileState::Missing,
        _ => FileState::Invalid,
    }
}

/// Verified input for `persist`. Secrets are wiped from memory when dropped.
pub struct SetupData {
    pub language: Language,
    pub guild_id: u64,
    pub token: Zeroizing<String>,
    pub passphrase: Zeroizing<String>,
}

impl SetupData {
    pub fn validate(&self) -> Result<()> {
        if self.guild_id == 0 {
            bail!("Invalid server ID");
        }
        let unusable = |c: char| c.is_whitespace() || c.is_control();
        if self.token.is_empty() || self.token.len() > 4096 || self.token.contains(unusable) {
            bail!("Invalid bot token");
        }
        if self.passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
            bail!("Vault passphrase must have at least {MIN_PASSPHRASE_CHARS} characters");
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Vault,
    Runtime,
    Bootstrap,
}

/// Save the setup, or finish an interrupted one. Valid files are never replaced.
///
/// NOTE: Blocks for a noticeable time because the key derivation is slow on
/// purpose. Async code must call it through `tokio::task::spawn_blocking`.
pub fn persist(paths: &Paths, data: &SetupData) -> Result<()> {
    persist_with(paths, data, |_| Ok(()))
}

/// `before` runs before each step; tests use it to simulate interruptions.
fn persist_with(
    paths: &Paths,
    data: &SetupData,
    mut before: impl FnMut(Step) -> Result<()>,
) -> Result<()> {
    data.validate()?;
    let status = SetupStatus::inspect(paths);
    if status.vault == FileState::Invalid || status.runtime == FileState::Invalid {
        bail!("Existing configuration is damaged; run 'westmarch doctor'");
    }

    // Compare with an existing runtime file first, before writing anything.
    let config = if status.runtime == FileState::Valid {
        let existing = paths.load_runtime()?;
        if existing.guild_id != data.guild_id {
            bail!("An interrupted setup was started for a different server ID");
        }
        existing
    } else {
        RuntimeConfig {
            test: false,
            schema_version: 1,
            guild_id: data.guild_id,
            language: data.language,
        }
    };

    if status.vault == FileState::Missing {
        before(Step::Vault)?;
        let vault = Vault::encrypt(&data.token, &data.passphrase)?;
        atomic_write(&paths.vault(), toml::to_string_pretty(&vault)?.as_bytes())?;
    }
    // Always check the file on disk, whether new or from an earlier attempt.
    let saved = Vault::load(&paths.vault())?.decrypt(&data.passphrase)?;
    if *saved != *data.token {
        bail!("The saved vault contains a different token; token rotation is not supported yet");
    }

    if status.runtime == FileState::Missing {
        before(Step::Runtime)?;
        let text = toml::to_string_pretty(&config)?;
        atomic_write(&paths.runtime(), text.as_bytes())?;
    }

    before(Step::Bootstrap)?;
    let cleared = Bootstrap {
        language: config.language,
        guild_id: config.guild_id.to_string(),
        bot_token: String::new(),
    };
    atomic_write(
        &paths.bootstrap(),
        toml::to_string_pretty(&cleared)?.as_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "synthetic-token";

    fn data() -> SetupData {
        SetupData {
            language: Language::En,
            guild_id: 42,
            token: Zeroizing::new(TOKEN.into()),
            passphrase: Zeroizing::new("test passphrase 123".into()),
        }
    }

    /// Instance whose bootstrap file contains the plaintext token.
    fn instance() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        paths.init().unwrap();
        let bootstrap = format!("guild_id = \"42\"\nbot_token = \"{TOKEN}\"\n");
        std::fs::write(paths.bootstrap(), bootstrap).unwrap();
        (dir, paths)
    }

    fn state(paths: &Paths) -> SetupState {
        SetupStatus::inspect(paths).state()
    }

    #[test]
    fn interruption_at_every_step_can_be_resumed() {
        for failing in [Step::Vault, Step::Runtime, Step::Bootstrap] {
            let (_dir, paths) = instance();
            let result = persist_with(&paths, &data(), |step| {
                if step == failing {
                    bail!("simulated interruption");
                }
                Ok(())
            });
            assert!(result.is_err());
            let expected = if failing == Step::Vault {
                SetupState::Fresh
            } else {
                SetupState::Interrupted
            };
            assert_eq!(state(&paths), expected, "{failing:?}");
            // The plaintext token must survive until everything is saved.
            assert_eq!(paths.load_bootstrap().unwrap().bot_token, TOKEN);

            let vault_before = std::fs::read(paths.vault()).ok();
            persist(&paths, &data()).unwrap();
            assert_eq!(state(&paths), SetupState::Complete);
            assert!(paths.load_bootstrap().unwrap().bot_token.is_empty());
            if let Some(before) = vault_before {
                assert_eq!(std::fs::read(paths.vault()).unwrap(), before);
            }
        }
    }

    #[test]
    fn resume_rejects_different_data_without_changes() {
        let (_dir, paths) = instance();
        persist(&paths, &data()).unwrap();
        let before = std::fs::read(paths.vault()).unwrap();
        let wrong_guild = SetupData {
            guild_id: 7,
            ..data()
        };
        let wrong_token = SetupData {
            token: Zeroizing::new("other-token".into()),
            ..data()
        };
        let wrong_passphrase = SetupData {
            passphrase: Zeroizing::new("another passphrase".into()),
            ..data()
        };
        for wrong in [wrong_guild, wrong_token, wrong_passphrase] {
            assert!(persist(&paths, &wrong).is_err());
        }
        assert_eq!(std::fs::read(paths.vault()).unwrap(), before);
        assert_eq!(paths.load_runtime().unwrap().guild_id, 42);
    }

    #[test]
    fn lost_vault_is_rebuilt_but_damaged_files_are_never_replaced() {
        let (_dir, paths) = instance();
        persist(&paths, &data()).unwrap();
        std::fs::remove_file(paths.vault()).unwrap();
        assert_eq!(state(&paths), SetupState::Interrupted);
        persist(&paths, &data()).unwrap();
        assert_eq!(state(&paths), SetupState::Complete);

        for file in [paths.vault(), paths.runtime()] {
            let good = std::fs::read(&file).unwrap();
            std::fs::write(&file, "garbage").unwrap();
            assert_eq!(state(&paths), SetupState::Damaged);
            assert!(persist(&paths, &data()).is_err());
            assert_eq!(std::fs::read(&file).unwrap(), b"garbage");
            std::fs::write(&file, good).unwrap();
        }
    }

    #[test]
    fn fresh_and_invalid_bootstrap_are_distinguished() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        assert_eq!(state(&paths), SetupState::Fresh);
        paths.init().unwrap();
        assert_eq!(state(&paths), SetupState::Fresh);
        std::fs::write(paths.bootstrap(), "bot_token = ").unwrap();
        assert_eq!(state(&paths), SetupState::Damaged);
    }

    #[test]
    fn unusable_input_is_rejected() {
        for token in ["", "with space", "line\nbreak"] {
            let bad = SetupData {
                token: Zeroizing::new(token.into()),
                ..data()
            };
            assert!(bad.validate().is_err());
        }
        let shortest = SetupData {
            passphrase: Zeroizing::new("123456".into()),
            ..data()
        };
        assert!(shortest.validate().is_ok());
        let short = SetupData {
            passphrase: Zeroizing::new("12345".into()),
            ..data()
        };
        assert!(short.validate().is_err());
    }
}
