//! Embedded database: typed records in transactions.
//!
//! Every record is stored as JSON under the key `kind/number`. That keeps the
//! file readable for exports and lets fields be added later with
//! `#[serde(default)]`, without a migration.
use anyhow::{bail, Context, Result};
use redb::{ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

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

fn scan_reverse(
    table: &impl ReadableTable<&'static str, &'static [u8]>,
    prefix: &str,
    mut f: impl FnMut(&[u8]) -> Result<bool>,
) -> Result<()> {
    // '~' comes after all digits, so this is behind the last number.
    let end = format!("{prefix}~");
    for entry in table.range(prefix..end.as_str())?.rev() {
        if !f(entry?.1.value())? {
            break;
        }
    }
    Ok(())
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).context("Damaged database record")
}

fn get(
    table: &impl ReadableTable<&'static str, &'static [u8]>,
    key: &str,
) -> Result<Option<Vec<u8>>> {
    Ok(table.get(key)?.map(|value| value.value().to_vec()))
}

fn scan(
    table: &impl ReadableTable<&'static str, &'static [u8]>,
    prefix: &str,
) -> Result<Vec<Vec<u8>>> {
    let mut values = Vec::new();
    for entry in table.range(prefix..)? {
        let (key, value) = entry?;
        if !key.value().starts_with(prefix) {
            break;
        }
        values.push(value.value().to_vec());
    }
    Ok(values)
}

pub struct ReadTx(redb::ReadOnlyTable<&'static str, &'static [u8]>);

impl Read for ReadTx {
    fn raw(&self, key: &str) -> Result<Option<Vec<u8>>> {
        get(&self.0, key)
    }
    fn raw_all(&self, prefix: &str) -> Result<Vec<Vec<u8>>> {
        scan(&self.0, prefix)
    }
    fn raw_reverse(&self, prefix: &str, f: impl FnMut(&[u8]) -> Result<bool>) -> Result<()> {
        scan_reverse(&self.0, prefix, f)
    }
}

pub struct WriteTx<'a>(redb::Table<'a, &'static str, &'static [u8]>);

impl Read for WriteTx<'_> {
    fn raw(&self, key: &str) -> Result<Option<Vec<u8>>> {
        get(&self.0, key)
    }
    fn raw_all(&self, prefix: &str) -> Result<Vec<Vec<u8>>> {
        scan(&self.0, prefix)
    }
    fn raw_reverse(&self, prefix: &str, f: impl FnMut(&[u8]) -> Result<bool>) -> Result<()> {
        scan_reverse(&self.0, prefix, f)
    }
}

impl WriteTx<'_> {
    pub fn save<R: Record>(&mut self, record: &R) -> Result<()> {
        let bytes = serde_json::to_vec(record)?;
        self.0
            .insert(key(R::KIND, record.id()).as_str(), bytes.as_slice())?;
        Ok(())
    }

    pub fn delete<R: Record>(&mut self, id: u64) -> Result<()> {
        self.0.remove(key(R::KIND, id).as_str())?;
        Ok(())
    }

    /// Values without a type of our own, such as the data of modules.
    /// `None` deletes the value.
    pub(crate) fn put_raw(&mut self, key: &str, value: Option<&[u8]>) -> Result<()> {
        match value {
            Some(value) => self.0.insert(key, value)?,
            None => self.0.remove(key)?,
        };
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
        self.0.insert(counter.as_str(), next.as_slice())?;
        Ok(id)
    }
}

pub struct Database(redb::Database);

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        let database = redb::Database::builder()
            .set_cache_size(CACHE_BYTES)
            .create(path)
            .context("Cannot open the database; is the bot already running?")?;
        let database = Self(database);
        let version = database.write(|tx| {
            if let Some(bytes) = tx.raw(SCHEMA_KEY)? {
                return decode(&bytes);
            }
            let version = serde_json::to_vec(&SCHEMA_VERSION)?;
            tx.0.insert(SCHEMA_KEY, version.as_slice())?;
            Ok(SCHEMA_VERSION)
        })?;
        if version != SCHEMA_VERSION {
            bail!("The database belongs to another program version ({version})");
        }
        Ok(database)
    }

    /// Consistent view; never waits for writers.
    pub fn read<T>(&self, f: impl FnOnce(&ReadTx) -> Result<T>) -> Result<T> {
        let transaction = self.0.begin_read()?;
        f(&ReadTx(transaction.open_table(RECORDS)?))
    }

    /// Everything in `f` is saved together, or nothing at all if it fails.
    /// Only one write runs at a time, so checks inside `f` stay valid.
    pub fn write<T>(&self, f: impl FnOnce(&mut WriteTx) -> Result<T>) -> Result<T> {
        let transaction = self.0.begin_write()?;
        let result = {
            let mut tx = WriteTx(transaction.open_table(RECORDS)?);
            f(&mut tx)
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

/// Neutral export for backups and for moving to another database.
impl Database {
    pub fn export(&self) -> Result<Vec<u8>> {
        let (body, records) = self.read(|tx| {
            let (mut body, mut records) = (Vec::new(), 0);
            for entry in tx.0.iter()? {
                let (key, value) = entry?;
                let record = ExportedRecord {
                    key: key.value().to_owned(),
                    value: decode(value.value())?,
                };
                serde_json::to_writer(&mut body, &record)?;
                body.push(b'\n');
                records += 1;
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
        let end = file.iter().position(|b| *b == b'\n');
        let (head, body) = file.split_at(end.context("Not an export file")? + 1);
        let manifest: Manifest = serde_json::from_slice(head).context("Not an export file")?;
        if manifest.format != EXPORT_FORMAT || manifest.schema != SCHEMA_VERSION {
            bail!("The export belongs to another program version");
        }
        if hex::encode(Sha256::digest(body)) != manifest.sha256 {
            bail!("The export file is damaged (wrong checksum)");
        }
        self.write(|tx| {
            // NOTE: Never mix two communities. A new database contains only
            // its schema version.
            if tx.0.len()? > 1 {
                bail!("The database already contains data; import needs an empty one");
            }
            for line in body.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
                let record: ExportedRecord = decode(line)?;
                let value = serde_json::to_vec(&record.value)?;
                tx.0.insert(record.key.as_str(), value.as_slice())?;
            }
            if tx.0.len()? != u64::try_from(manifest.records)? {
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
