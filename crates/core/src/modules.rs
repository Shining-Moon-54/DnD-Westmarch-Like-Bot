//! Versioned module packages. A package is either a page with fixed texts
//! (`panel`, a TOML file) or a program (`program`, a WebAssembly file, which
//! contains the same description). `programs` runs the latter.
use crate::config::{atomic_write, read_text_limit, Language, Paths};
use anyhow::{anyhow, bail, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::SystemTime,
};

/// Largest package of any kind.
pub const MAX_PACKAGE_BYTES: usize = 8 * 1024 * 1024;
/// Largest description, which is also the complete package of a panel.
const MAX_DESCRIPTION_BYTES: usize = 64 * 1024;
const MAX_MODULES: usize = 128;
const MAX_REGISTRY_BYTES: usize = 4 * 1024 * 1024;
/// NOTE: Panels and programs have separate versions, so that a change for
/// programs does not make the panels of all users incompatible.
pub const MODULE_API: u32 = 1;
pub const PROGRAM_API: u32 = 2;
/// How WebAssembly files begin, and the section that holds the description.
const PROGRAM_START: &[u8] = b"\0asm\x01\0\0\0";
const DESCRIPTION_SECTION: &[u8] = b"westmarch";

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Panel,
    Program,
}

/// What a program may do beyond showing pages and keeping its own data.
/// Enabling the module grants everything it asks for.
///
/// NOTE: Never add a permission that hands out permissions or changes modules
/// or settings. Those rights stay with administrators (decision of the owner).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Read approved characters.
    Characters,
    /// Read the quests that the person asking may see.
    Quests,
    /// Send private messages.
    Messages,
    /// Write in the channel that an administrator has chosen for the module.
    Posts,
    /// Read currencies, items and what the person asking owns.
    Economy,
    /// Give goods to people, and take them from the person asking.
    Goods,
    /// Work without a click, at a time the module has chosen.
    Timers,
    /// Load from D&D Beyond when somebody asks for it.
    Beyond,
    /// Exchange data with the website or database that an administrator has
    /// entered for the module.
    Website,
}

impl Permission {
    /// Shown to administrators before they enable a module.
    pub fn text(self, lang: Language) -> &'static str {
        match self {
            Self::Characters => lang.text(
                "Freigegebene Charaktere lesen (Name, Klassen, Level, Spieler)",
                "Read approved characters (name, classes, level, player)",
            ),
            Self::Quests => lang.text(
                "Quests lesen, die der Benutzer sehen darf",
                "Read quests that the user may see",
            ),
            Self::Messages => lang.text(
                "Private Nachrichten über den Bot verschicken",
                "Send private messages through the bot",
            ),
            Self::Posts => lang.text(
                "Öffentlich schreiben, nur in dem Kanal, den du unten einstellst",
                "Write publicly, only in the channel that you set below",
            ),
            Self::Economy => lang.text(
                "Währungen und Gegenstände lesen, dazu den Besitz des Benutzers",
                "Read currencies and items, and what the user owns",
            ),
            Self::Goods => lang.text(
                "Währungen und Gegenstände an alle vergeben und dem Benutzer abziehen, der gerade klickt",
                "Give currencies and items to everybody, and take them from the user who clicks",
            ),
            Self::Timers => lang.text(
                "Zu bestimmten Zeiten von selbst arbeiten",
                "Work on its own at certain times",
            ),
            Self::Beyond => lang.text(
                "Von D&D Beyond laden, wenn ein Benutzer das anstößt",
                "Load from D&D Beyond when a user asks for it",
            ),
            Self::Website => lang.text(
                "Daten mit der Webseite oder Datenbank austauschen, die du unten einstellst",
                "Exchange data with the website or database that you set below",
            ),
        }
    }
}

/// Content of a module file, exactly as distributed.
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
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub permissions: BTreeSet<Permission>,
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
    /// Whether an administrator has to choose a channel or enter a website.
    pub fn has_settings(&self) -> bool {
        let needs = [Permission::Posts, Permission::Website];
        needs.iter().any(|p| self.permissions.contains(p))
    }

    pub fn validate(&self) -> Result<()> {
        let api = match self.kind {
            Kind::Panel => MODULE_API,
            Kind::Program => PROGRAM_API,
        };
        if self.schema_version != 1 || self.core_api != api {
            bail!("Incompatible module API");
        }
        if self.kind == Kind::Panel && !self.permissions.is_empty() {
            bail!("Panels cannot have permissions");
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleState {
    Enabled,
    Disabled,
    /// Written for another module API or damaged; can only be updated or removed.
    Incompatible,
}

impl Installed {
    /// NOTE: Enabled modules were already validated when the registry was
    /// loaded, so the common case costs nothing here.
    pub fn state(&self) -> ModuleState {
        if self.enabled {
            ModuleState::Enabled
        } else if self.package.validate().is_err() {
            ModuleState::Incompatible
        } else {
            ModuleState::Disabled
        }
    }
}

/// Content of `modules.json`: all installed modules by ID.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    pub modules: BTreeMap<String, Installed>,
}

impl Registry {
    fn is_enabled(&self, id: &str) -> bool {
        self.modules.get(id).is_some_and(|m| m.enabled)
    }

    fn find(&self, id: &str) -> Result<&Installed> {
        self.modules
            .get(id)
            .ok_or_else(|| anyhow!("Unknown module"))
    }

    /// Treat every module that cannot work as disabled.
    ///
    /// NOTE: One bad entry must never block the other modules, otherwise it
    /// could not even be removed. Disabling a module can break the modules that
    /// need it, so repeat until nothing changes. The result reaches the disk
    /// only with the next intentional change.
    fn disable_unusable(&mut self) {
        loop {
            let unusable: Vec<String> = self
                .modules
                .iter()
                .filter(|(_, m)| {
                    m.enabled
                        && (m.package.validate().is_err()
                            || m.package.requires.iter().any(|d| !self.is_enabled(d)))
                })
                .map(|(id, _)| id.clone())
                .collect();
            if unusable.is_empty() {
                return;
            }
            for id in unusable {
                if let Some(module) = self.modules.get_mut(&id) {
                    module.enabled = false;
                }
            }
        }
    }
}

/// Find the description inside a WebAssembly file, without running anything.
///
/// The file is a list of sections: one byte for the kind, the length, and the
/// content. Kind 0 is for free use and starts with a name.
fn program_description(raw: &[u8]) -> Option<&[u8]> {
    let mut rest = raw.strip_prefix(PROGRAM_START)?;
    while let Some((kind, after)) = rest.split_first() {
        let (length, after) = read_length(after)?;
        let (section, next) = after.split_at_checked(length)?;
        rest = next;
        if *kind == 0 {
            let (length, section) = read_length(section)?;
            let (name, content) = section.split_at_checked(length)?;
            if name == DESCRIPTION_SECTION {
                return Some(content);
            }
        }
    }
    None
}

/// Numbers are stored in groups of seven bits, the lowest group first. The
/// highest bit of each byte says whether another one follows.
fn read_length(mut raw: &[u8]) -> Option<(usize, &[u8])> {
    let mut value = 0;
    for shift in [0, 7, 14, 21, 28] {
        let (byte, rest) = raw.split_first()?;
        raw = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some((usize::try_from(value).ok()?, raw));
        }
    }
    None
}

/// Validate the exact distributed bytes before taking the registry lock.
fn checked_package(raw: &[u8], expected_sha256: &str) -> Result<Installed> {
    if raw.len() > MAX_PACKAGE_BYTES {
        bail!("Module package too large");
    }
    let digest = hex::encode(Sha256::digest(raw));
    if expected_sha256.len() != 64 || !digest.eq_ignore_ascii_case(expected_sha256) {
        bail!("SHA-256 mismatch");
    }
    let is_program = raw.starts_with(PROGRAM_START);
    let description = if is_program {
        program_description(raw).ok_or_else(|| anyhow!("The program has no description"))?
    } else {
        raw
    };
    if description.len() > MAX_DESCRIPTION_BYTES {
        bail!("Module package too large");
    }
    let package: Package = toml::from_str(std::str::from_utf8(description)?)?;
    if is_program != (package.kind == Kind::Program) {
        bail!("Module kind does not match the file");
    }
    package.validate()?;
    Ok(Installed {
        package,
        sha256: digest,
        enabled: false,
    })
}

// A package may refer to a not-yet-installed dependency. Reject a cycle
// through the candidate even when its modules are all disabled.
fn check_cycle(registry: &Registry, package: &Package) -> Result<()> {
    let mut pending = package.requires.clone();
    let mut visited = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if id == package.id {
            bail!("Module dependency cycle");
        }
        if visited.insert(id.clone()) {
            if let Some(dep) = registry.modules.get(&id) {
                pending.extend(dep.package.requires.iter().cloned());
            }
        }
    }
    Ok(())
}

/// Identifies one version of the registry file. Every save creates a new file,
/// so comparing these values replaces reading it again.
#[derive(Clone, PartialEq, Eq)]
struct FileStamp {
    modified: SystemTime,
    size: u64,
    #[cfg(unix)]
    inode: u64,
}

impl FileStamp {
    /// `None` if the file does not exist or cannot be inspected.
    fn of(path: &Path) -> Option<Self> {
        let data = fs::metadata(path).ok()?;
        Some(Self {
            modified: data.modified().ok()?,
            size: data.len(),
            #[cfg(unix)]
            inode: std::os::unix::fs::MetadataExt::ino(&data),
        })
    }
}

/// The last registry read, together with the file version it came from.
type CachedRegistry = Option<(FileStamp, Arc<Registry>)>;

/// Persistent module registry, shared safely by the CLI and the running bot.
///
/// The last version read stays in memory. Clones share it.
///
/// NOTE: All methods except `cached` may block on file access or a lock. Async
/// code must call them through `tokio::task::spawn_blocking`.
#[derive(Clone)]
pub struct ModuleStore {
    paths: Paths,
    cache: Arc<Mutex<CachedRegistry>>,
}

impl ModuleStore {
    /// Where this instance keeps its files.
    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    pub fn new(paths: Paths) -> Self {
        Self {
            paths,
            cache: Arc::default(),
        }
    }

    /// The lock file is separate because `modules.json` is replaced on writing.
    /// The operating system releases the lock when the file is closed.
    fn open_lock(&self) -> Result<File> {
        Ok(OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.paths.module_lock())?)
    }

    /// Load the registry. The caller must hold the lock.
    fn load(&self) -> Result<Registry> {
        let path = self.paths.module_state();
        if !path.exists() {
            return Ok(Registry::default());
        }
        let mut registry: Registry =
            serde_json::from_str(&read_text_limit(&path, MAX_REGISTRY_BYTES)?)?;
        if registry.modules.iter().any(|(id, m)| *id != m.package.id) {
            bail!("Invalid registry entry");
        }
        registry.disable_unusable();
        Ok(registry)
    }

    /// The registry from memory, or `None` if it has to be read first. Only
    /// compares file metadata, so it is fast enough for async code.
    pub fn cached(&self) -> Option<Arc<Registry>> {
        let current = FileStamp::of(&self.paths.module_state())?;
        let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        let (stamp, registry) = cache.as_ref()?;
        (*stamp == current).then(|| Arc::clone(registry))
    }

    /// NOTE: Call this only while holding the file lock. Otherwise another
    /// process could replace the file between loading and stamping it.
    fn remember(&self, registry: Registry) -> Arc<Registry> {
        let registry = Arc::new(registry);
        let stamp = FileStamp::of(&self.paths.module_state());
        *self.cache.lock().unwrap_or_else(PoisonError::into_inner) =
            stamp.map(|stamp| (stamp, Arc::clone(&registry)));
        registry
    }

    /// Current state of all modules, from memory if the file has not changed.
    pub fn snapshot(&self) -> Result<Arc<Registry>> {
        if let Some(registry) = self.cached() {
            return Ok(registry);
        }
        if !self.paths.module_state().exists() {
            return Ok(Arc::default());
        }
        // A shared lock: readers never wait for each other.
        let lock = self.open_lock()?;
        FileExt::lock_shared(&lock)?;
        Ok(self.remember(self.load()?))
    }

    /// Change the registry under an exclusive lock. Nothing is saved if `f` fails.
    fn modify<T>(&self, f: impl FnOnce(&mut Registry) -> Result<T>) -> Result<T> {
        let lock = self.open_lock()?;
        FileExt::lock_exclusive(&lock)?;
        let mut registry = self.load()?;
        let result = f(&mut registry)?;
        let bytes = serde_json::to_vec_pretty(&registry)?;
        if bytes.len() > MAX_REGISTRY_BYTES {
            bail!("Registry exceeds size limit");
        }
        atomic_write(&self.paths.module_state(), &bytes)?;
        self.remove_old_programs(&registry);
        self.remember(registry);
        Ok(result)
    }

    pub fn list(&self) -> Result<Vec<Installed>> {
        Ok(self.snapshot()?.modules.values().cloned().collect())
    }

    pub fn get(&self, id: &str) -> Result<Option<Installed>> {
        Ok(self.snapshot()?.modules.get(id).cloned())
    }

    /// Keep the file of a program. Its name is its checksum, so a new version
    /// never replaces the file that the registry still refers to.
    fn save_program(&self, installed: &Installed, raw: &[u8]) -> Result<()> {
        if installed.package.kind == Kind::Program {
            fs::create_dir_all(self.paths.programs())?;
            atomic_write(&self.paths.program(&installed.sha256), raw)?;
        }
        Ok(())
    }

    /// Delete files of programs that are no longer installed. Problems are
    /// ignored, because a file too many does no harm.
    fn remove_old_programs(&self, registry: &Registry) {
        let Ok(files) = fs::read_dir(self.paths.programs()) else {
            return;
        };
        for file in files.flatten() {
            let path = file.path();
            let mut installed = registry.modules.values();
            if !installed.any(|m| self.paths.program(&m.sha256) == path) {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// Add a verified package. It always starts disabled.
    pub fn install(&self, raw: &[u8], expected_sha256: &str) -> Result<Installed> {
        let installed = checked_package(raw, expected_sha256)?;
        self.modify(|r| {
            if r.modules.contains_key(&installed.package.id) {
                bail!("Module already installed; use an explicit update");
            }
            if r.modules.len() >= MAX_MODULES {
                bail!("Module registry capacity reached");
            }
            check_cycle(r, &installed.package)?;
            self.save_program(&installed, raw)?;
            r.modules
                .insert(installed.package.id.clone(), installed.clone());
            Ok(installed)
        })
    }

    /// Replace a disabled package with a strictly newer, verified version.
    /// No implicit enabling or dependency activation.
    pub fn update(&self, id: &str, raw: &[u8], expected_sha256: &str) -> Result<Installed> {
        let replacement = checked_package(raw, expected_sha256)?;
        if replacement.package.id != id {
            bail!("Update package does not match the requested module ID");
        }
        self.modify(|r| {
            let current = r.find(id)?;
            if current.enabled {
                bail!("Disable module before updating");
            }
            let old = semver::Version::parse(&current.package.version)?;
            let new = semver::Version::parse(&replacement.package.version)?;
            if !new.cmp_precedence(&old).is_gt() {
                bail!("Update must have a strictly newer version");
            }
            check_cycle(r, &replacement.package)?;
            self.save_program(&replacement, raw)?;
            r.modules.insert(id.to_owned(), replacement.clone());
            Ok(replacement)
        })
    }

    /// Remove the package. Never delete the data that a program has stored
    /// or silently remove/deactivate dependent packages.
    pub fn remove(&self, id: &str) -> Result<()> {
        self.modify(|r| {
            let current = r.find(id)?;
            if current.enabled {
                bail!("Disable module before removing");
            }
            if let Some(dependent) = r
                .modules
                .values()
                .find(|m| m.package.requires.iter().any(|d| d == id))
            {
                bail!(
                    "Remove or update dependent module first: {}",
                    dependent.package.id
                );
            }
            r.modules.remove(id);
            Ok(())
        })
    }

    /// Switch a module on or off without touching its dependencies.
    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        self.modify(|r| {
            let target = r.find(id)?;
            if enabled {
                target.package.validate()?;
                for dep in &target.package.requires {
                    if !r.is_enabled(dep) {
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
            if let Some(module) = r.modules.get_mut(id) {
                module.enabled = enabled;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn raw(id: &str, requires: Vec<String>) -> Vec<u8> {
        versioned(id, "0.1.0", requires)
    }

    fn versioned(id: &str, version: &str, requires: Vec<String>) -> Vec<u8> {
        toml::to_string(&Package {
            schema_version: 1,
            core_api: MODULE_API,
            id: id.into(),
            version: version.into(),
            kind: Kind::Panel,
            requires,
            permissions: BTreeSet::new(),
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
    fn update(s: &ModuleStore, id: &str, raw: &[u8]) -> Result<Installed> {
        s.update(id, raw, &hex::encode(Sha256::digest(raw)))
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

    #[test]
    fn update_requires_disabled_module_matching_id_and_higher_version() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths::new(tmp.path());
        let s = ModuleStore::new(paths.clone());
        install(&s, &raw("panel", vec![]));
        s.set_enabled("panel", true).unwrap();
        let next = versioned("panel", "0.2.0", vec![]);
        assert!(update(&s, "panel", &next).is_err());
        s.set_enabled("panel", false).unwrap();
        let before = std::fs::read(paths.module_state()).unwrap();
        assert!(s.update("panel", &next, &"0".repeat(64)).is_err());
        let unknown = versioned("unknown", "0.2.0", vec![]);
        assert!(update(&s, "unknown", &unknown).is_err());
        let mut incompatible: Package =
            toml::from_str(std::str::from_utf8(&next).unwrap()).unwrap();
        incompatible.core_api += 1;
        let incompatible = toml::to_string(&incompatible).unwrap();
        assert!(update(&s, "panel", incompatible.as_bytes()).is_err());
        assert!(update(&s, "panel", &vec![0; MAX_PACKAGE_BYTES + 1]).is_err());
        assert!(update(&s, "panel", &versioned("other", "0.2.0", vec![])).is_err());
        for v in ["0.0.9", "0.1.0", "0.1.0+build", "0.1.0-rc.2"] {
            assert!(update(&s, "panel", &versioned("panel", v, vec![])).is_err());
        }
        assert_eq!(std::fs::read(paths.module_state()).unwrap(), before);
        let installed = update(&s, "panel", &next).unwrap();
        assert!(!installed.enabled);
        let reopened = ModuleStore::new(paths).get("panel").unwrap().unwrap();
        assert_eq!(reopened.package.version, "0.2.0");
        assert_eq!(reopened.sha256, hex::encode(Sha256::digest(&next)));
        assert!(!reopened.enabled);
    }

    #[test]
    fn update_and_install_reject_new_dependency_cycles() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths::new(tmp.path());
        let s = ModuleStore::new(paths.clone());
        install(&s, &raw("child", vec!["parent".into()]));
        install(&s, &raw("grandchild", vec!["child".into()]));
        let before = std::fs::read(paths.module_state()).unwrap();
        let parent = raw("parent", vec!["grandchild".into()]);
        assert!(s
            .install(&parent, &hex::encode(Sha256::digest(&parent)))
            .is_err());
        assert_eq!(std::fs::read(paths.module_state()).unwrap(), before);
        install(&s, &raw("parent", vec![]));
        let before = std::fs::read(paths.module_state()).unwrap();
        let cycle = versioned("parent", "0.2.0", vec!["grandchild".into()]);
        assert!(update(&s, "parent", &cycle).is_err());
        assert_eq!(std::fs::read(paths.module_state()).unwrap(), before);
        let next = versioned("parent", "0.2.0", vec!["newdep".into()]);
        update(&s, "parent", &next).unwrap();
        assert!(s.set_enabled("parent", true).is_err());
        install(&s, &raw("newdep", vec![]));
        s.set_enabled("newdep", true).unwrap();
        s.set_enabled("parent", true).unwrap();
        s.set_enabled("child", true).unwrap();
        s.set_enabled("grandchild", true).unwrap();
    }

    #[test]
    fn remove_refuses_enabled_and_required_packages_and_preserves_others() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths::new(tmp.path());
        let s = ModuleStore::new(paths.clone());
        install(&s, &raw("parent", vec![]));
        install(&s, &raw("child", vec!["parent".into()]));
        install(&s, &raw("independent", vec![]));
        s.set_enabled("parent", true).unwrap();
        s.set_enabled("independent", true).unwrap();
        assert!(s.remove("parent").is_err());
        s.set_enabled("parent", false).unwrap();
        let before = std::fs::read(paths.module_state()).unwrap();
        assert!(s.remove("parent").is_err());
        assert!(s.remove("missing").is_err());
        assert!(s.remove("independent").is_err());
        assert_eq!(std::fs::read(paths.module_state()).unwrap(), before);
        s.remove("child").unwrap();
        s.remove("parent").unwrap();
        let remaining = ModuleStore::new(paths).list().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].package.id, "independent");
        assert!(remaining[0].enabled);
    }

    #[test]
    fn remove_and_enable_are_serialized() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths::new(tmp.path());
        let s = ModuleStore::new(paths.clone());
        install(&s, &raw("panel", vec![]));
        let other = ModuleStore::new(paths);
        let remove = std::thread::spawn(move || other.remove("panel"));
        let enabled = s.set_enabled("panel", true).is_ok();
        let removed = remove.join().unwrap().is_ok();
        assert_ne!(enabled, removed);
        if enabled {
            assert!(s.get("panel").unwrap().unwrap().enabled);
        } else {
            assert!(s.get("panel").unwrap().is_none());
        }
    }

    /// Rewrite the registry file as if another core version had saved it.
    fn edit_registry(paths: &Paths, edit: impl FnOnce(&mut serde_json::Value)) {
        let raw = std::fs::read(paths.module_state()).unwrap();
        let mut json: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        edit(&mut json["modules"]);
        std::fs::write(paths.module_state(), json.to_string()).unwrap();
    }

    #[test]
    fn incompatible_module_does_not_block_the_others() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths::new(tmp.path());
        let s = ModuleStore::new(paths.clone());
        install(&s, &raw("healthy", vec![]));
        install(&s, &raw("old", vec![]));
        install(&s, &raw("child", vec!["old".into()]));
        install(&s, &raw("grandchild", vec!["child".into()]));
        for id in ["healthy", "old", "child", "grandchild"] {
            s.set_enabled(id, true).unwrap();
        }
        edit_registry(&paths, |m| m["old"]["package"]["core_api"] = 99.into());

        let state = |id: &str| s.get(id).unwrap().unwrap().state();
        assert_eq!(state("healthy"), ModuleState::Enabled);
        assert_eq!(state("old"), ModuleState::Incompatible);
        assert_eq!(state("child"), ModuleState::Disabled);
        assert_eq!(state("grandchild"), ModuleState::Disabled);
        assert!(s.set_enabled("old", true).is_err());

        // Both ways out work: update to a compatible version, or remove it.
        update(&s, "old", &versioned("old", "0.2.0", vec![])).unwrap();
        assert_eq!(state("old"), ModuleState::Disabled);
        edit_registry(&paths, |m| m["old"]["package"]["core_api"] = 99.into());
        for id in ["grandchild", "child", "old"] {
            s.remove(id).unwrap();
        }
        assert_eq!(state("healthy"), ModuleState::Enabled);
    }

    #[test]
    fn damaged_registry_is_reported_and_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths::new(tmp.path());
        let s = ModuleStore::new(paths.clone());
        std::fs::write(paths.module_state(), "{broken").unwrap();
        let package = raw("panel", vec![]);
        assert!(s.list().is_err());
        assert!(s
            .install(&package, &hex::encode(Sha256::digest(&package)))
            .is_err());
        assert_eq!(std::fs::read(paths.module_state()).unwrap(), b"{broken");
    }

    #[test]
    fn reading_does_not_create_files() {
        let tmp = tempfile::tempdir().unwrap();
        let s = ModuleStore::new(Paths::new(tmp.path()));
        assert!(s.list().unwrap().is_empty());
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    }

    #[test]
    fn memory_copy_follows_changes_by_other_processes() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths::new(tmp.path());
        let bot = ModuleStore::new(paths.clone());
        assert!(bot.cached().is_none());
        install(&bot, &raw("panel", vec![]));
        let first = bot.cached().expect("kept after writing");
        assert!(Arc::ptr_eq(&first, &bot.snapshot().unwrap()));

        // A separate store behaves like the CLI in another process.
        let cli = ModuleStore::new(paths.clone());
        for enabled in [true, false, true] {
            cli.set_enabled("panel", enabled).unwrap();
            assert!(bot.cached().is_none());
            assert_eq!(bot.get("panel").unwrap().unwrap().enabled, enabled);
            assert!(bot.cached().is_some());
        }

        // Damage must be noticed, too, not hidden by the copy in memory.
        std::fs::write(paths.module_state(), "{broken").unwrap();
        assert!(bot.snapshot().is_err());
        std::fs::remove_file(paths.module_state()).unwrap();
        assert!(bot.list().unwrap().is_empty());
    }
}
