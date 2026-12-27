//! PostgreSQL as the place for the community data.
//!
//! All records are kept in memory as well, so reading is as fast as with the
//! local file. A change is sent as one single statement: it needs one round
//! trip, and the server saves either everything or nothing.
//!
//! NOTE: The copy in memory is right only as long as nobody else writes. Every
//! change therefore replaces a random mark in the table `westmarch_state`. If
//! somebody else has replaced it, this program stops writing. That is better
//! than a lock on the server: it cannot be left behind after a crash, and it
//! also works through connection poolers.
use anyhow::{anyhow, bail, Result};
use postgres::{
    config::{Host, SslMode},
    types::Type,
    Client, Config, NoTls,
};
use rand_core::{OsRng, RngCore};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio_postgres_rustls::MakeRustlsConnect;

/// All records by key, as JSON.
pub(super) type Records = BTreeMap<String, Arc<[u8]>>;

/// NOTE: `json` instead of `jsonb`, because it keeps the text exactly as it is
/// and allows every character. The order of the keys must not depend on the
/// language of the server.
const TABLES: &str = r#"
    CREATE TABLE IF NOT EXISTS westmarch_records (
        key text COLLATE "C" PRIMARY KEY,
        value json NOT NULL
    );
    CREATE TABLE IF NOT EXISTS westmarch_state (
        only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
        mark text NOT NULL
    );
    INSERT INTO westmarch_state (mark) VALUES ('new') ON CONFLICT DO NOTHING;
"#;

/// Saves everything if the mark is still ours, and nothing otherwise.
const SAVE: &str = "
    WITH turn AS (
        UPDATE westmarch_state SET mark = $1 WHERE mark = $2 RETURNING mark
    ), removed AS (
        DELETE FROM westmarch_records
        WHERE key = ANY ($3) AND EXISTS (SELECT FROM turn)
    ), saved AS (
        INSERT INTO westmarch_records (key, value)
        SELECT new.key, new.value::json FROM unnest($4, $5) AS new (key, value)
        WHERE EXISTS (SELECT FROM turn)
        ON CONFLICT (key) DO UPDATE SET value = excluded.value
    )
    SELECT mark FROM turn";

/// Where the database is and how to get in. Contains the password, so it has no
/// `Debug` and must never be printed.
pub struct Address {
    config: Config,
    tls: rustls::ClientConfig,
}

impl Address {
    /// `text` looks like `postgresql://name:password@host/database`.
    ///
    /// NOTE: Errors must not quote the text.
    pub fn new(text: &str, tls: rustls::ClientConfig) -> Result<Self> {
        let mut config: Config = text.trim().parse().map_err(|_| {
            anyhow!("Invalid address; expected postgresql://name:password@host/database")
        })?;
        if config.get_hosts().is_empty() {
            bail!("The address of the database has no host");
        }
        // The usual setting would check certificates only sometimes, and leave out
        // the encryption without saying so. Servers on the same computer often
        // have a certificate that nobody can check, and need none.
        if config.get_ssl_mode() == SslMode::Prefer {
            config.ssl_mode(if is_this_computer(&config) {
                SslMode::Disable
            } else {
                SslMode::Require
            });
        }
        config
            .application_name("westmarch")
            .connect_timeout(Duration::from_secs(5))
            .tcp_user_timeout(Duration::from_secs(5))
            .keepalives_idle(Duration::from_secs(60));
        Ok(Self { config, tls })
    }

    fn connect(&self) -> Result<Connection> {
        let client = if self.config.get_ssl_mode() == SslMode::Disable {
            self.config.connect(NoTls)
        } else {
            let tls = MakeRustlsConnect::new(self.tls.clone());
            self.config.connect(tls)
        };
        client
            .map(|client| Connection(Some(client)))
            .map_err(|error| explain(&error))
    }
}

fn is_this_computer(config: &Config) -> bool {
    config.get_hosts().iter().all(|host| match host {
        Host::Tcp(name) => matches!(name.as_str(), "localhost" | "127.0.0.1" | "::1"),
        #[cfg(unix)]
        Host::Unix(_) => true,
    })
}

/// NOTE: Texts of the library can contain details of the address or records.
/// The code of the server is enough to find the reason.
fn explain(error: &postgres::Error) -> anyhow::Error {
    match error.code() {
        Some(code) => anyhow!(
            "The PostgreSQL server refused the request (code {})",
            code.code()
        ),
        None => anyhow!("The PostgreSQL server is not reachable (network, certificate or address)"),
    }
}

/// NOTE: The library closes a connection by waiting for the server, which is
/// not possible on the thread of the event loop. So another thread does it.
struct Connection(Option<Client>);

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(client) = self.0.take() {
            let _ = std::thread::spawn(move || drop(client)).join();
        }
    }
}

impl Connection {
    fn is_open(&self) -> bool {
        self.0.as_ref().is_some_and(|client| !client.is_closed())
    }

    fn client(&mut self) -> &mut Client {
        self.0.as_mut().expect("only empty while dropping")
    }

    fn mark(&mut self) -> Result<String, postgres::Error> {
        let rows = self
            .client()
            .query_typed("SELECT mark FROM westmarch_state", &[])?;
        Ok(rows.first().map_or_else(String::new, |row| row.get(0)))
    }

    fn load(&mut self) -> Result<Records, postgres::Error> {
        let rows = self
            .client()
            .query_typed("SELECT key, value::text FROM westmarch_records", &[])?;
        let records = rows.iter().map(|row| {
            let value: &str = row.get(1);
            (row.get(0), Arc::from(value.as_bytes()))
        });
        Ok(records.collect())
    }

    /// Whether the mark was still the expected one.
    fn save(&mut self, change: &Change, old_mark: &str) -> Result<bool, postgres::Error> {
        let (mut removed, mut keys, mut values) = (Vec::new(), Vec::new(), Vec::new());
        for (key, value) in &change.records {
            match value {
                Some(value) => {
                    keys.push(key.as_str());
                    // Always JSON that we have written ourselves.
                    values.push(String::from_utf8_lossy(value));
                }
                None => removed.push(key.as_str()),
            }
        }
        let values: Vec<&str> = values.iter().map(AsRef::as_ref).collect();
        let rows = self.client().query_typed(
            SAVE,
            &[
                (&change.mark, Type::TEXT),
                (&old_mark, Type::TEXT),
                (&removed, Type::TEXT_ARRAY),
                (&keys, Type::TEXT_ARRAY),
                (&values, Type::TEXT_ARRAY),
            ],
        )?;
        Ok(!rows.is_empty())
    }
}

/// `None` removes a record.
pub(super) type Changes = BTreeMap<String, Option<Vec<u8>>>;

struct Change {
    records: Changes,
    /// Becomes the new mark, and so proves that the change has arrived.
    mark: String,
}

fn new_mark() -> String {
    let mut bytes = [0; 16];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

struct Writer {
    /// `None` after a problem with the network.
    connection: Option<Connection>,
    /// The mark of our last change.
    mark: String,
    /// The connection broke while saving, so it is not known whether this
    /// change has arrived. Has to be found out before anything else is saved.
    unsure: Option<Change>,
    is_replaced: bool,
}

impl Writer {
    fn connection(&mut self, address: &Address) -> Result<&mut Connection> {
        let usable = self.connection.take().filter(Connection::is_open);
        let connection = match usable {
            Some(connection) => connection,
            None => address.connect()?,
        };
        Ok(self.connection.insert(connection))
    }

    fn replaced(&mut self) -> anyhow::Error {
        if !self.is_replaced {
            // The people in Discord see only that something did not work.
            eprintln!("Another program has taken over the database, so nothing is saved here anymore. Stop one of them and restart this one.");
        }
        self.is_replaced = true;
        anyhow!("Another program uses the database now; stop it and restart this one")
    }

    /// Returns `false` if the connection broke and the result is not known.
    fn send(&mut self, address: &Address, change: &Change) -> Result<bool> {
        let old_mark = self.mark.clone();
        let connection = self.connection(address)?;
        match connection.save(change, &old_mark) {
            Ok(true) => Ok(true),
            // A first attempt that arrived late looks like somebody else.
            Ok(false) if connection.mark().is_ok_and(|m| m == change.mark) => Ok(true),
            Ok(false) => Err(self.replaced()),
            // The server has answered, so nothing was saved.
            Err(error) if error.code().is_some() => Err(explain(&error)),
            Err(_) => {
                eprintln!("The connection to the PostgreSQL server broke; trying again.");
                self.connection = None;
                Ok(false)
            }
        }
    }
}

/// The database on the server, together with its copy in memory.
pub(super) struct Server {
    address: Address,
    records: Mutex<Arc<Records>>,
    writer: Mutex<Writer>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Server {
    /// Load everything. With `takes_over`, another program that still uses the
    /// database can no longer write.
    pub fn open(address: Address, takes_over: bool) -> Result<Self> {
        let mut connection = address.connect()?;
        // Asking first allows an account that may not create tables.
        if connection.mark().is_err() {
            let tables = connection.client().batch_execute(TABLES);
            tables.map_err(|error| explain(&error))?;
        }
        let mut mark = connection.mark().map_err(|error| explain(&error))?;
        if takes_over {
            let change = Change {
                records: Changes::new(),
                mark: new_mark(),
            };
            let is_ours = connection.save(&change, &mark);
            if !is_ours.map_err(|error| explain(&error))? {
                bail!("Another program is just starting with this database");
            }
            mark = change.mark;
        }
        // NOTE: After taking over, so that nothing can change in between.
        let records = connection.load().map_err(|error| explain(&error))?;
        Ok(Self {
            address,
            records: Mutex::new(Arc::new(records)),
            writer: Mutex::new(Writer {
                connection: Some(connection),
                mark,
                unsure: None,
                is_replaced: false,
            }),
        })
    }

    pub fn records(&self) -> Arc<Records> {
        Arc::clone(&lock(&self.records))
    }

    /// Only one write runs at a time. Nobody has to wait for it to read.
    pub fn write<T>(&self, f: impl FnOnce(Arc<Records>) -> Result<(T, Changes)>) -> Result<T> {
        let mut writer = lock(&self.writer);
        // Not repeated: the person has been told that it did not work.
        self.find_out(&mut writer)?;
        if writer.is_replaced {
            return Err(writer.replaced());
        }
        let (value, records) = f(self.records())?;
        if !records.is_empty() {
            let mark = new_mark();
            self.save(&mut writer, Change { records, mark })?;
        }
        Ok(value)
    }

    fn save(&self, writer: &mut Writer, change: Change) -> Result<()> {
        if writer.send(&self.address, &change)? {
            self.apply(writer, change);
            return Ok(());
        }
        // The usual reason is a connection that has been idle for too long, so
        // a second attempt helps.
        writer.unsure = Some(change);
        if let Some(change) = self.find_out(writer)? {
            if writer.send(&self.address, &change)? {
                self.apply(writer, change);
            } else {
                writer.unsure = Some(change);
                bail!("The connection to the PostgreSQL server is broken");
            }
        }
        Ok(())
    }

    /// Whether the open change has arrived. Returns it if not.
    fn find_out(&self, writer: &mut Writer) -> Result<Option<Change>> {
        let Some(change) = writer.unsure.take() else {
            return Ok(None);
        };
        let mark = writer
            .connection(&self.address)
            .and_then(|c| c.mark().map_err(|error| explain(&error)));
        match mark {
            Ok(mark) if mark == change.mark => {
                self.apply(writer, change);
                Ok(None)
            }
            Ok(mark) if mark == writer.mark => Ok(Some(change)),
            Ok(_) => Err(writer.replaced()),
            Err(error) => {
                writer.connection = None;
                writer.unsure = Some(change);
                Err(error)
            }
        }
    }

    /// Repeat a saved change in memory.
    fn apply(&self, writer: &mut Writer, change: Change) {
        writer.mark = change.mark;
        // Copies the list only while somebody is reading, never the contents.
        let mut records = lock(&self.records);
        let records = Arc::make_mut(&mut records);
        for (key, value) in change.records {
            match value {
                Some(value) => records.insert(key, value.into()),
                None => records.remove(&key),
            };
        }
    }
}
