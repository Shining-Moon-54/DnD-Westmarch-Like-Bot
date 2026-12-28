//! Runtime paths, configuration and atomically persisted files.
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    De,
    En,
}

impl Language {
    pub fn text<'a>(self, de: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::De => de,
            Self::En => en,
        }
    }
}

/// First-run input. This is the only file that may briefly hold a plaintext token.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bootstrap {
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub guild_id: String,
    #[serde(default)]
    pub bot_token: String,
}

/// Non-secret settings used by `westmarch run`.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeConfig {
    pub schema_version: u32,
    pub language: Language,
    pub guild_id: u64,
    /// A copy on a test server, see `test_mode`. Older versions refuse a file
    /// with this line, which is right: they would write to the real people.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub test: bool,
}

impl RuntimeConfig {
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != 1 || self.guild_id == 0 {
            bail!("Unsupported config schema or invalid guild ID");
        }
        Ok(())
    }
}

/// Locations of all files belonging to one bot instance.
#[derive(Clone)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Create the data directory, readable by the current user only.
    fn ensure_root(&self) -> Result<()> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(&self.root)
            .with_context(|| format!("Cannot create {}", self.root.display()))
    }

    /// Prepare a new instance. Returns `true` if a bootstrap file was created.
    ///
    /// NOTE: Existing files are never overwritten. Only setup commands may call
    /// this; read-only commands must not create anything on a mistyped path.
    pub fn init(&self) -> Result<bool> {
        self.ensure_root()?;
        let path = self.bootstrap();
        if path.exists() || self.runtime().exists() {
            return Ok(false);
        }
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&path) {
            Ok(mut file) => {
                file.write_all(toml::to_string_pretty(&Bootstrap::default())?.as_bytes())?;
                file.sync_all()?;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
            Err(err) => return Err(err.into()),
        }
        Ok(true)
    }

    pub fn bootstrap(&self) -> PathBuf {
        self.root.join("bootstrap.toml")
    }
    pub fn runtime(&self) -> PathBuf {
        self.root.join("runtime.toml")
    }
    pub fn vault(&self) -> PathBuf {
        self.root.join("credentials.toml")
    }
    pub fn module_state(&self) -> PathBuf {
        self.root.join("modules.json")
    }
    pub fn module_lock(&self) -> PathBuf {
        self.root.join("modules.lock")
    }
    /// Files of installed modules with own code, named by their checksum.
    pub fn programs(&self) -> PathBuf {
        self.root.join("modules")
    }
    pub fn program(&self, sha256: &str) -> PathBuf {
        self.programs().join(format!("{sha256}.wasm"))
    }
    /// Certificate of the website on the internet, with its private key.
    pub fn certificate(&self) -> PathBuf {
        self.root.join("website-certificate.json")
    }
    pub fn database(&self) -> PathBuf {
        self.root.join("westmarch.redb")
    }
    /// Encrypted address of the PostgreSQL server. NOTE: If this file exists,
    /// the community data is on the server and not in `database`.
    pub fn server(&self) -> PathBuf {
        self.root.join("database.toml")
    }
    /// Provider of the AI with its key, encrypted.
    pub fn ai(&self) -> PathBuf {
        self.root.join("ai.toml")
    }
    /// NOTE: `Guild::open` expects the maps next to the database.
    pub fn maps(&self) -> PathBuf {
        self.root.join("maps")
    }

    pub fn load_runtime(&self) -> Result<RuntimeConfig> {
        let config: RuntimeConfig = toml::from_str(&read_text_limit(&self.runtime(), 16_384)?)
            .map_err(|_| anyhow::anyhow!("Invalid runtime configuration"))?;
        config.validate()?;
        Ok(config)
    }
    pub fn load_bootstrap(&self) -> Result<Bootstrap> {
        // Do not display parser diagnostics; the input may contain a token.
        toml::from_str(&read_text_limit(&self.bootstrap(), 16_384)?).map_err(|_| {
            anyhow::anyhow!(
                "Invalid bootstrap configuration; check its syntax without sharing secrets"
            )
        })
    }
}

/// Read a UTF-8 file, refusing anything larger than `max` bytes.
pub fn read_text_limit(path: &Path, max: usize) -> Result<String> {
    let file = fs::File::open(path).with_context(|| format!("Cannot read {}", path.display()))?;
    let mut content = Vec::new();
    file.take((max + 1) as u64).read_to_end(&mut content)?;
    if content.len() > max {
        bail!("File exceeds size limit");
    }
    Ok(String::from_utf8(content)?)
}

/// Replace a file completely or not at all, even if the process is interrupted.
///
/// NOTE: The temporary file must be in the same directory; renaming is only
/// atomic within one filesystem. It is created with owner-only permissions.
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path.parent().context("Missing parent directory")?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    {
        fs::File::open(parent)?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_run_never_overwrites_bootstrap() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        assert!(paths.init().unwrap());
        let data = "language = \"en\"\nguild_id = \"42\"\nbot_token = \"\"\n";
        atomic_write(&paths.bootstrap(), data.as_bytes()).unwrap();
        assert!(!paths.init().unwrap());
        assert_eq!(paths.load_bootstrap().unwrap().guild_id, "42");
    }
}
