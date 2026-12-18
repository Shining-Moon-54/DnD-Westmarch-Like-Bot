//! Versioned declarative module packages. They are data, not executable code.
use crate::config::{atomic_write, read_text_limit, Language, Paths};
use anyhow::{anyhow, bail, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::OpenOptions,
};

pub const MAX_PACKAGE_BYTES: usize = 64 * 1024;
const MAX_REGISTRY_BYTES: usize = 4 * 1024 * 1024;
pub const MODULE_API: u32 = 1;

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Panel,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub schema_version: u32,
    pub core_api: u32,
    pub id: String,
    pub version: String,
    pub kind: Kind,
    #[serde(default)]
    pub requires: Vec<String>,
    pub title_de: String,
    pub title_en: String,
    pub body_de: String,
    pub body_en: String,
}

pub fn valid_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 48
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
}

impl Package {
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != 1 || self.core_api != MODULE_API {
            bail!("Incompatible module API");
        }
        if !valid_id(&self.id) || semver::Version::parse(&self.version).is_err() {
            bail!("Invalid module ID or version");
        }
        let mut deps = BTreeSet::new();
        if self.requires.len() > 16
            || self
                .requires
                .iter()
                .any(|d| !valid_id(d) || d == &self.id || !deps.insert(d))
        {
            bail!("Invalid module dependency");
        }
        for title in [&self.title_de, &self.title_en] {
            if title.trim().is_empty() || title.chars().count() > 100 {
                bail!("Invalid panel title");
            }
        }
        for body in [&self.body_de, &self.body_en] {
            if body.trim().is_empty() || body.chars().count() > 1400 {
                bail!("Invalid panel body");
            }
        }
        Ok(())
    }
    pub fn title(&self, lang: Language) -> &str {
        lang.text(&self.title_de, &self.title_en)
    }
    pub fn body(&self, lang: Language) -> &str {
        lang.text(&self.body_de, &self.body_en)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Installed {
    pub package: Package,
    pub sha256: String,
    pub enabled: bool,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    modules: BTreeMap<String, Installed>,
}

#[derive(Clone)]
pub struct ModuleStore {
    paths: Paths,
}

impl ModuleStore {
    pub fn new(paths: Paths) -> Self {
        Self { paths }
    }

    fn access<T>(&self, f: impl FnOnce(&mut Registry) -> Result<T>, write: bool) -> Result<T> {
        self.paths.init()?;
        // Cross-process lock: CLI and bot commands share the same state.
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.paths.module_lock())?;
        FileExt::lock_exclusive(&lock)?;
        let mut registry: Registry = if self.paths.module_state().exists() {
            serde_json::from_str(&read_text_limit(
                &self.paths.module_state(),
                MAX_REGISTRY_BYTES,
            )?)?
        } else {
            Registry::default()
        };
        for (id, installed) in &registry.modules {
            installed.package.validate()?;
            if id != &installed.package.id {
                bail!("Invalid registry entry");
            }
            if installed.enabled
                && installed
                    .package
                    .requires
                    .iter()
                    .any(|d| !registry.modules.get(d).is_some_and(|m| m.enabled))
            {
                bail!("Registry has an enabled module with disabled dependency");
            }
        }
        let result = f(&mut registry)?;
        if write {
            let bytes = serde_json::to_vec_pretty(&registry)?;
            if bytes.len() > MAX_REGISTRY_BYTES {
                bail!("Registry exceeds size limit");
            }
            atomic_write(&self.paths.module_state(), &bytes)?;
        }
        FileExt::unlock(&lock)?;
        Ok(result)
    }

    pub fn list(&self) -> Result<Vec<Installed>> {
        self.access(|r| Ok(r.modules.values().cloned().collect()), false)
    }
    pub fn get(&self, id: &str) -> Result<Option<Installed>> {
        self.access(|r| Ok(r.modules.get(id).cloned()), false)
    }
    pub fn install(&self, raw: &[u8], expected_sha256: &str) -> Result<Installed> {
        if raw.len() > MAX_PACKAGE_BYTES {
            bail!("Module package too large");
        }
        let digest = hex::encode(Sha256::digest(raw));
        if expected_sha256.len() != 64 || !digest.eq_ignore_ascii_case(expected_sha256) {
            bail!("SHA-256 mismatch");
        }
        let package: Package = toml::from_str(std::str::from_utf8(raw)?)?;
        package.validate()?;
        self.access(
            |r| {
                if r.modules.contains_key(&package.id) {
                    bail!("Module already installed; replacement is not supported in alpha");
                }
                if r.modules.len() >= 128 {
                    bail!("Module registry capacity reached");
                }
                let installed = Installed {
                    package,
                    sha256: digest,
                    enabled: false,
                };
                r.modules
                    .insert(installed.package.id.clone(), installed.clone());
                Ok(installed)
            },
            true,
        )
    }
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        self.access(
            |r| {
                let target = r.modules.get(id).ok_or_else(|| anyhow!("Unknown module"))?;
                if enabled {
                    for dep in &target.package.requires {
                        if !r.modules.get(dep).is_some_and(|d| d.enabled) {
                            bail!("Enable required module first: {dep}");
                        }
                    }
                } else if let Some(dependent) = r
                    .modules
                    .values()
                    .find(|m| m.enabled && m.package.requires.iter().any(|d| d == id))
                {
                    bail!("Disable dependent module first: {}", dependent.package.id);
                }
                r.modules.get_mut(id).expect("checked above").enabled = enabled;
                Ok(())
            },
            true,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn raw(id: &str, requires: Vec<String>) -> Vec<u8> {
        toml::to_string(&Package {
            schema_version: 1,
            core_api: MODULE_API,
            id: id.into(),
            version: "0.1.0".into(),
            kind: Kind::Panel,
            requires,
            title_de: "Titel".into(),
            title_en: "Title".into(),
            body_de: "Inhalt".into(),
            body_en: "Content".into(),
        })
        .unwrap()
        .into_bytes()
    }
    fn install(s: &ModuleStore, raw: &[u8]) {
        s.install(raw, &hex::encode(Sha256::digest(raw))).unwrap();
    }
    #[test]
    fn packages_are_disabled_until_explicitly_enabled_and_persist() {
        let tmp = tempfile::tempdir().unwrap();
        let p = Paths::new(tmp.path());
        let s = ModuleStore::new(p.clone());
        assert!(s.list().unwrap().is_empty());
        install(&s, &raw("panel", vec![]));
        assert!(!s.get("panel").unwrap().unwrap().enabled);
        s.set_enabled("panel", true).unwrap();
        assert!(ModuleStore::new(p).get("panel").unwrap().unwrap().enabled);
        s.set_enabled("panel", false).unwrap();
        assert!(!s.get("panel").unwrap().unwrap().enabled);
    }
    #[test]
    fn dependencies_and_hash_are_enforced() {
        let tmp = tempfile::tempdir().unwrap();
        let s = ModuleStore::new(Paths::new(tmp.path()));
        let bytes = raw("child", vec!["parent".into()]);
        assert!(s.install(&bytes, &"0".repeat(64)).is_err());
        install(&s, &bytes);
        assert!(s.set_enabled("child", true).is_err());
        install(&s, &raw("parent", vec![]));
        s.set_enabled("parent", true).unwrap();
        s.set_enabled("child", true).unwrap();
        assert!(s.set_enabled("parent", false).is_err());
        s.set_enabled("child", false).unwrap();
        s.set_enabled("parent", false).unwrap();
        assert!(!valid_id("../evil"));
    }
}
