//! A copy of the instance for trying things out on a test server.
//!
//! NOTE: The copy uses the same bot, so Discord would let it write on the real
//! server and to real people. Therefore it forgets everything that leads there
//! (`detach`), and private messages appear only in its own main menu. Whatever
//! new writes to Discord or to an own website must be covered here, too.
use crate::{
    backups::{copy_map, create_private, images, module_files},
    config::{atomic_write, Paths, RuntimeConfig},
    guild::{Guild, Pending},
    quests,
    rules::Rule,
    settings::{Feature, Settings},
    store::{Database, Read, WriteTx},
};
use anyhow::{ensure, Context, Result};
use std::{fs, io};

/// Copy everything into a new folder. The original is only read.
///
/// NOTE: The runtime file is written last. Without it, an interrupted copy
/// does not start.
pub fn copy_instance(db: &Database, from: &Paths, to: &Paths, guild_id: u64) -> Result<()> {
    let config = from.load_runtime()?;
    ensure!(
        guild_id != config.guild_id,
        "The test needs another Discord server / Der Test braucht einen anderen Discord-Server"
    );
    let is_free = match fs::read_dir(&to.root) {
        Ok(mut entries) => entries.next().is_none(),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    };
    ensure!(
        is_free,
        "The folder must be new or empty / Der Ordner muss neu oder leer sein"
    );
    create_private(&to.root)?;
    for image in images(db)? {
        let image = image.to_string();
        let source = from.maps().join(&image);
        if source.exists() {
            copy_map(&source, &to.maps().join(&image))?;
        }
    }
    create_private(&to.programs())?;
    for file in module_files(from)? {
        fs::copy(from.programs().join(&file), to.programs().join(&file))?;
    }
    // Both keep their passphrase. NOTE: Never copy `database.toml`, or the
    // test would work on the real data.
    for (source, copy) in [
        (from.vault(), to.vault()),
        (from.ai(), to.ai()),
        (from.module_state(), to.module_state()),
    ] {
        if source.exists() {
            atomic_write(&copy, &fs::read(source)?)?;
        }
    }
    let copy = Database::open(&to.database())?;
    copy.import(&db.export_for_test()?)?;
    Guild::new(copy, to.maps())?.set_test(true)?;
    let config = RuntimeConfig {
        guild_id,
        test: true,
        ..config
    };
    let config = toml::to_string_pretty(&config).context("Cannot save the configuration")?;
    atomic_write(&to.runtime(), config.as_bytes())
}

/// Remove every way from the data to the real server.
fn detach(tx: &mut WriteTx, settings: &mut Settings) -> Result<()> {
    crate::boundaries::forget_all_for_test(tx)?;
    settings.moderator_role = None;
    settings.dm_role = None;
    settings.rights.clear();
    settings.quest_channel = None;
    settings.rules_forum = None;
    settings.moderator_channel = None;
    settings.website.domain = None;
    settings.website.portals.clear();
    // Channel and website of each module.
    settings.modules.clear();
    settings.features.remove(&Feature::Backups);
    settings.features.remove(&Feature::UpdateHints);
    quests::forget_posts(tx)?;
    for mut rule in tx.all::<Rule>()? {
        rule.post = None;
        tx.save(&rule)?;
    }
    for pending in tx.all::<Pending>()? {
        tx.delete::<Pending>(pending.id)?;
    }
    Ok(())
}

impl Guild {
    /// Called at every start with the value from the runtime file, because
    /// restoring a backup can bring data of the other kind.
    pub fn set_test(&self, test: bool) -> Result<()> {
        if self.settings().test == test {
            return Ok(());
        }
        self.change_settings(|tx, settings| {
            if test {
                detach(tx, settings)?;
            }
            settings.test = test;
            tx.save(settings)
        })?;
        if test {
            self.forget_inbox();
        }
        Ok(())
    }
}
