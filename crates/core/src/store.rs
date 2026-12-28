//! Community data: typed records in transactions, either in a local file (redb)
//! or on a PostgreSQL server (`server`).
//!
//! Every record is stored as JSON under the key `kind/number`. That keeps the
//! file readable for exports and lets fields be added later with
//! `#[serde(default)]`, without a migration.
mod server;

pub use server::Address;

use anyhow::{bail, Context, Result};
use redb::{ReadableDatabase, ReadableTable, TableDefinition};
use serde::{de::DeserializeOwned, Serialize};
use server::{Changes, Records, Server};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, ops::Bound, path::Path, sync::Arc};

const RECORDS: TableDefinition<&str, &[u8]> = TableDefinition::new("records");
/// The library default is 1 GiB. A community fits easily into a few MiB.
const CACHE_BYTES: usize = 4 * 1024 * 1024;
const SCHEMA_KEY: &str = "meta/schema";
/// NOTE: Increase this only together with a migration in `Database::open`.
const SCHEMA_VERSION: u32 = 1;

/// A type that can be stored.
///
/// NOTE: `KIND` is part of the file format and must never change.
pub trait Record: Serialize + DeserializeOwned {
    const KIND: &'static str;
    fn id(&self) -> u64;
}

/// Zero-padded, so that the alphabetical order equals the numerical order.
fn key(kind: &str, id: u64) -> String {
    format!("{kind}/{id:020}")
}

/// Reading works the same inside read and write transactions.
pub trait Read {
    fn raw(&self, key: &str) -> Result<Option<Vec<u8>>>;
    /// All values whose key starts with `prefix`, in key order.
    fn raw_all(&self, prefix: &str) -> Result<Vec<Vec<u8>>>;
    /// Like `raw_all`, but backwards and one by one until `f` returns false.
    fn raw_reverse(&self, prefix: &str, f: impl FnMut(&[u8]) -> Result<bool>) -> Result<()>;

    fn find<R: Record>(&self, id: u64) -> Result<Option<R>> {
        self.raw(&key(R::KIND, id))?
            .map(|bytes| decode(&bytes))
            .transpose()
    }

    fn all<R: Record>(&self) -> Result<Vec<R>> {
        self.raw_all(&format!("{}/", R::KIND))?
            .iter()
            .map(|bytes| decode(bytes))
            .collect()
    }

    /// The newest matching records, newest first. Stops as soon as possible.
    fn latest<R: Record>(&self, limit: usize, wanted: impl Fn(&R) -> bool) -> Result<Vec<R>> {
        let mut found = Vec::new();
        self.raw_reverse(&format!("{}/", R::KIND), |bytes| {
            let record: R = decode(bytes)?;
            if found.len() < limit && wanted(&record) {
                found.push(record);
            }
            Ok(found.len() < limit)
        })?;
        Ok(found)
    }
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).context("Damaged database record")
}

type Table<'a> = redb::Table<'a, &'static str, &'static [u8]>;

/// Reading a table of the local file.
trait ReadTable: ReadableTable<&'static str, &'static [u8]> {
    fn value(&self, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.get(key)?.map(|value| value.value().to_vec()))
    }

    fn values(&self, prefix: &str) -> Result<Vec<Vec<u8>>> {
        let mut values = Vec::new();
        for entry in self.range(prefix..)? {
            let (key, value) = entry?;
            if !key.value().starts_with(prefix) {
                break;
            }
            values.push(value.value().to_vec());
        }
        Ok(values)
    }

    fn reverse(&self, prefix: &str, mut f: impl FnMut(&[u8]) -> Result<bool>) -> Result<()> {
        for entry in self.range(prefix..end_of(prefix).as_str())?.rev() {
            if !f(entry?.1.value())? {
                break;
            }
        }
        Ok(())
    }
}

impl<T: ReadableTable<&'static str, &'static [u8]>> ReadTable for T {}

/// '~' comes after all digits, so this is behind the last number.
fn end_of(prefix: &str) -> String {
    format!("{prefix}~")
}

/// The records of a server with the changes of the running transaction.
pub struct Draft {
    records: Arc<Records>,
    changes: Changes,
}

impl Draft {
    fn new(records: Arc<Records>) -> Self {
        Self {
            records,
            changes: Changes::new(),
        }
    }

    fn value(&self, key: &str) -> Option<Vec<u8>> {
        match self.changes.get(key) {
            Some(changed) => changed.clone(),
            None => self.records.get(key).map(|value| value.to_vec()),
        }
    }

    /// Everything whose key starts with `prefix`, in order.
    fn entries(&self, prefix: &str) -> BTreeMap<&str, &[u8]> {
        let records = self.records.range::<str, _>(from(prefix));
        let records = records.take_while(|(key, _)| key.starts_with(prefix));
        let mut entries: BTreeMap<_, _> = records.map(|(k, v)| (k.as_str(), &**v)).collect();
        let changes = self.changes.range::<str, _>(from(prefix));
        for (key, value) in changes.take_while(|(key, _)| key.starts_with(prefix)) {
            match value {
                Some(value) => entries.insert(key, value),
                None => entries.remove(key.as_str()),
            };
        }
        entries
    }

    fn values(&self, prefix: &str) -> Vec<Vec<u8>> {
        let entries = self.entries(prefix).into_values();
        entries.map(<[u8]>::to_vec).collect()
    }

    fn reverse(&self, prefix: &str, mut f: impl FnMut(&[u8]) -> Result<bool>) -> Result<()> {
        let end = end_of(prefix);
        // Usually nothing has changed, and then only the end is looked at.
        if self.changes.is_empty() {
            let range = (Bound::Included(prefix), Bound::Excluded(end.as_str()));
            for (_, value) in self.records.range::<str, _>(range).rev() {
                if !f(value)? {
                    break;
                }
            }
            return Ok(());
        }
        for (key, value) in self.entries(prefix).into_iter().rev() {
            if key < end.as_str() && !f(value)? {
                break;
            }
        }
        Ok(())
    }
}

fn from(start: &str) -> (Bound<&str>, Bound<&str>) {
    (Bound::Included(start), Bound::Unbounded)
}

type LocalTable = redb::ReadOnlyTable<&'static str, &'static [u8]>;

pub struct ReadTx(Reading);

enum Reading {
    File(LocalTable),
    Server(Draft),
}

impl Read for ReadTx {
    fn raw(&self, key: &str) -> Result<Option<Vec<u8>>> {
        match &self.0 {
            Reading::File(table) => table.value(key),
            Reading::Server(draft) => Ok(draft.value(key)),
        }
    }
    fn raw_all(&self, prefix: &str) -> Result<Vec<Vec<u8>>> {
        match &self.0 {
            Reading::File(table) => table.values(prefix),
            Reading::Server(draft) => Ok(draft.values(prefix)),
        }
    }
    fn raw_reverse(&self, prefix: &str, f: impl FnMut(&[u8]) -> Result<bool>) -> Result<()> {
        match &self.0 {
            Reading::File(table) => table.reverse(prefix, f),
            Reading::Server(draft) => draft.reverse(prefix, f),
        }
    }
}

pub struct WriteTx<'a>(Writing<'a>);

enum Writing<'a> {
    File(Table<'a>),
    Server(Draft),
}

impl Read for WriteTx<'_> {
    fn raw(&self, key: &str) -> Result<Option<Vec<u8>>> {
        match &self.0 {
            Writing::File(table) => table.value(key),
            Writing::Server(draft) => Ok(draft.value(key)),
        }
    }
    fn raw_all(&self, prefix: &str) -> Result<Vec<Vec<u8>>> {
        match &self.0 {
            Writing::File(table) => table.values(prefix),
            Writing::Server(draft) => Ok(draft.values(prefix)),
        }
    }
    fn raw_reverse(&self, prefix: &str, f: impl FnMut(&[u8]) -> Result<bool>) -> Result<()> {
        match &self.0 {
            Writing::File(table) => table.reverse(prefix, f),
            Writing::Server(draft) => draft.reverse(prefix, f),
        }
    }
}

impl WriteTx<'_> {
    pub fn save<R: Record>(&mut self, record: &R) -> Result<()> {
        let bytes = serde_json::to_vec(record)?;
        self.put_raw(&key(R::KIND, record.id()), Some(&bytes))
    }

    pub fn delete<R: Record>(&mut self, id: u64) -> Result<()> {
        self.put_raw(&key(R::KIND, id), None)
    }

    /// Values without a type of our own, such as the data of modules.
    /// `None` deletes the value.
    pub(crate) fn put_raw(&mut self, key: &str, value: Option<&[u8]>) -> Result<()> {
        match (&mut self.0, value) {
            (Writing::File(table), Some(value)) => {
                table.insert(key, value)?;
            }
            (Writing::File(table), None) => {
                table.remove(key)?;
            }
            (Writing::Server(draft), value) => {
                let value = value.map(<[u8]>::to_vec);
                draft.changes.insert(key.to_owned(), value);
            }
        }
        Ok(())
    }

    /// Delete everything, also the numbers for new records.
    fn clear(&mut self) -> Result<()> {
        match &mut self.0 {
            Writing::File(table) => table.retain(|_, _| false)?,
            Writing::Server(draft) => {
                let saved = draft.records.keys().map(|key| (key.clone(), None));
                draft.changes = saved.collect();
            }
        }
        Ok(())
    }

    /// A new number for this kind. Numbers of deleted records are not reused.
    pub fn next_id<R: Record>(&mut self) -> Result<u64> {
        let counter = format!("meta/next-{}", R::KIND);
        let id: u64 = match self.raw(&counter)? {
            Some(bytes) => decode(&bytes)?,
            None => 1,
        };
        let next = serde_json::to_vec(&(id + 1))?;
        self.put_raw(&counter, Some(&next))?;
        Ok(id)
    }
}

pub struct Database(Place);

enum Place {
    File(redb::Database),
    /// Boxed, because it is much larger than the other.
    Server(Box<Server>),
}

impl Database {
    /// The local file; created if it does not exist.
    pub fn open(path: &Path) -> Result<Self> {
        let database = redb::Database::builder()
            .set_cache_size(CACHE_BYTES)
            .create(path)
            .context("Cannot open the database; is the bot already running?")?;
        Self(Place::File(database)).checked()
    }

    /// A PostgreSQL server; its tables are created if they do not exist.
    ///
    /// NOTE: Another bot that still uses the database can no longer write.
    pub fn open_server(address: Address) -> Result<Self> {
        Self(Place::Server(Box::new(Server::open(address, true)?))).checked()
    }

    /// Only for reading, also while the bot is running.
    pub fn view_server(address: Address) -> Result<Self> {
        Ok(Self(Place::Server(Box::new(Server::open(address, false)?))))
    }

    fn checked(self) -> Result<Self> {
        let version = self.write(|tx| {
            if let Some(bytes) = tx.raw(SCHEMA_KEY)? {
                return decode(&bytes);
            }
            tx.put_raw(SCHEMA_KEY, Some(&serde_json::to_vec(&SCHEMA_VERSION)?))?;
            Ok(SCHEMA_VERSION)
        })?;
        if version != SCHEMA_VERSION {
            bail!("The database belongs to another program version ({version})");
        }
        Ok(self)
    }

    /// Consistent view; never waits for writers.
    pub fn read<T>(&self, f: impl FnOnce(&ReadTx) -> Result<T>) -> Result<T> {
        let tx = match &self.0 {
            Place::File(file) => Reading::File(file.begin_read()?.open_table(RECORDS)?),
            Place::Server(server) => Reading::Server(Draft::new(server.records())),
        };
        f(&ReadTx(tx))
    }

    /// Everything in `f` is saved together, or nothing at all if it fails.
    /// Only one write runs at a time, so checks inside `f` stay valid.
    pub fn write<T>(&self, f: impl FnOnce(&mut WriteTx) -> Result<T>) -> Result<T> {
        match &self.0 {
            Place::File(file) => write_file(file, f),
            Place::Server(server) => server.write(|records| {
                let mut tx = WriteTx(Writing::Server(Draft::new(records)));
                let value = f(&mut tx)?;
                match tx.0 {
                    Writing::Server(draft) => Ok((value, draft.changes)),
                    Writing::File(_) => unreachable!("created above"),
                }
            }),
        }
    }
}

fn write_file<T>(file: &redb::Database, f: impl FnOnce(&mut WriteTx) -> Result<T>) -> Result<T> {
    let transaction = file.begin_write()?;
    let result = {
        let table = transaction.open_table(RECORDS)?;
        f(&mut WriteTx(Writing::File(table)))
    };
    match result {
        Ok(value) => {
            transaction.commit()?;
            Ok(value)
        }
        Err(error) => {
            transaction.abort()?;
            Err(error)
        }
    }
}

/// First line of an export file. The records follow, one per line.
#[derive(Serialize, serde::Deserialize)]
struct Manifest {
    format: String,
    schema: u32,
    records: usize,
    /// Over all lines after this one.
    sha256: String,
}

const EXPORT_FORMAT: &str = "westmarch-export";

#[derive(Serialize, serde::Deserialize)]
struct ExportedRecord {
    key: String,
    value: serde_json::Value,
}

/// The records in a file, after comparing the checksum.
fn open_export(file: &[u8]) -> Result<(Manifest, &[u8])> {
    let end = file.iter().position(|b| *b == b'\n');
    let (head, body) = file.split_at(end.context("Not an export file")? + 1);
    let manifest: Manifest = serde_json::from_slice(head).context("Not an export file")?;
    if manifest.format != EXPORT_FORMAT || manifest.schema != SCHEMA_VERSION {
        bail!("The export belongs to another program version");
    }
    if hex::encode(Sha256::digest(body)) != manifest.sha256 {
        bail!("The export file is damaged (wrong checksum)");
    }
    Ok((manifest, body))
}

/// Whether a file is complete and can be imported.
pub fn check_export(file: &[u8]) -> Result<()> {
    open_export(file).map(|_| ())
}

/// Neutral export for backups and for moving to another database.
impl Database {
    pub fn export(&self) -> Result<Vec<u8>> {
        self.export_filtered(|_| true)
    }

    /// For an isolated test instance: never copy personal safety profiles.
    pub fn export_for_test(&self) -> Result<Vec<u8>> {
        self.export_filtered(|key| {
            key.split_once('/')
                .is_none_or(|(kind, _)| kind != crate::boundaries::RECORD_KIND)
        })
    }

    fn export_filtered(&self, include: impl Fn(&str) -> bool) -> Result<Vec<u8>> {
        let (body, records) = self.read(|tx| {
            let (mut body, mut records) = (Vec::new(), 0);
            let mut add = |key: &str, value: &[u8]| -> Result<()> {
                if !include(key) {
                    return Ok(());
                }
                let record = ExportedRecord {
                    key: key.to_owned(),
                    value: decode(value)?,
                };
                serde_json::to_writer(&mut body, &record)?;
                body.push(b'\n');
                records += 1;
                Ok(())
            };
            match &tx.0 {
                Reading::File(table) => {
                    for entry in table.iter()? {
                        let (key, value) = entry?;
                        add(key.value(), value.value())?;
                    }
                }
                Reading::Server(draft) => {
                    for (key, value) in draft.records.iter() {
                        add(key, value)?;
                    }
                }
            }
            Ok((body, records))
        })?;
        let manifest = Manifest {
            format: EXPORT_FORMAT.into(),
            schema: SCHEMA_VERSION,
            records,
            sha256: hex::encode(Sha256::digest(&body)),
        };
        let mut file = serde_json::to_vec(&manifest)?;
        file.push(b'\n');
        file.extend(body);
        Ok(file)
    }

    /// Load an export into an empty database. Returns the number of records.
    pub fn import(&self, file: &[u8]) -> Result<usize> {
        self.load(file, false)
    }

    /// Like `import`, but deletes everything that is there. Both happen
    /// together or not at all.
    pub fn replace(&self, file: &[u8]) -> Result<usize> {
        self.load(file, true)
    }

    fn load(&self, file: &[u8], replace: bool) -> Result<usize> {
        let (manifest, body) = open_export(file)?;
        self.write(|tx| {
            if replace {
                tx.clear()?;
            }
            // NOTE: Never mix two communities. A new database contains only
            // its schema version.
            if tx.raw_all("")?.len() > 1 {
                bail!("The database already contains data; import needs an empty one");
            }
            for line in body.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
                let record: ExportedRecord = decode(line)?;
                let value = serde_json::to_vec(&record.value)?;
                tx.put_raw(&record.key, Some(&value))?;
            }
            if tx.raw_all("")?.len() != manifest.records {
                bail!("The export file is incomplete");
            }
            Ok(manifest.records)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Note(u64, String);
    impl Record for Note {
        const KIND: &'static str = "note";
        fn id(&self) -> u64 {
            self.0
        }
    }

    #[test]
    fn writes_are_complete_or_absent_and_survive_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.redb");
        let db = Database::open(&path).unwrap();
        for text in ["a", "b"] {
            db.write(|tx| {
                let id = tx.next_id::<Note>()?;
                tx.save(&Note(id, text.into()))
            })
            .unwrap();
        }
        let failed: Result<()> = db.write(|tx| {
            tx.save(&Note(1, "changed".into()))?;
            tx.next_id::<Note>()?;
            bail!("stop")
        });
        assert!(failed.is_err());
        drop(db);

        let db = Database::open(&path).unwrap();
        let notes: Vec<Note> = db.read(Read::all).unwrap();
        assert_eq!(notes, [Note(1, "a".into()), Note(2, "b".into())]);
        db.write(|tx| tx.delete::<Note>(1)).unwrap();
        assert_eq!(db.read(|tx| tx.find::<Note>(1)).unwrap(), None);
        assert_eq!(db.write(|tx| tx.next_id::<Note>()).unwrap(), 3);
        // A second process must not write at the same time.
        assert!(Database::open(&path).is_err());
    }

    #[test]
    fn exports_are_complete_checked_and_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let open = |name| Database::open(&dir.path().join(name)).unwrap();
        let (old, new) = (open("old"), open("new"));
        for id in 1..=20 {
            old.write(|tx| {
                tx.next_id::<Note>()?;
                tx.save(&Note(id, "ä\n".into()))
            })
            .unwrap();
        }
        let latest = old
            .read(|tx| tx.latest(2, |n: &Note| n.0.is_multiple_of(2)))
            .unwrap();
        assert_eq!((latest[0].0, latest[1].0), (20, 18));

        let file = old.export().unwrap();
        let mut damaged = file.clone();
        *damaged.last_mut().unwrap() = b' ';
        assert!(new.import(&damaged).is_err());
        assert_eq!(new.import(&file).unwrap(), 22);
        assert_eq!(new.export().unwrap(), file);
        assert!(new.import(&file).is_err());
    }
}
