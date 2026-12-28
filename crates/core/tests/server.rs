//! Community data on a PostgreSQL server, above all when something goes wrong.
//! Run by `scripts/postgres_test.sh`, which also repeats the other tests of the
//! core with a server.
use serde::{Deserialize, Serialize};
use std::{
    io::{Read as _, Write as _},
    net::{Shutdown, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
};
use westmarch_core::store::{Database, Read, Record};
#[path = "world/server.rs"]
mod server;
use server::{address, create, empty};

#[derive(Serialize, Deserialize, PartialEq, Debug)]
struct Note(u64, String);

impl Record for Note {
    const KIND: &'static str = "note";
    fn id(&self) -> u64 {
        self.0
    }
}

fn test_server() -> String {
    std::env::var("WESTMARCH_TEST_POSTGRES").expect("see scripts/postgres_test.sh")
}

fn add(db: &Database, text: &str) -> anyhow::Result<()> {
    db.write(|tx| {
        let id = tx.next_id::<Note>()?;
        tx.save(&Note(id, text.into()))
    })
}

fn notes(db: &Database) -> Vec<String> {
    let notes: Vec<Note> = db.read(Read::all).unwrap();
    notes.into_iter().map(|note| note.1).collect()
}

/// What is on the server, not in our memory.
fn saved(text: &str) -> Vec<String> {
    notes(&Database::view_server(address(text)).unwrap())
}

#[test]
#[ignore = "needs a PostgreSQL server"]
fn records_survive_and_move_in_both_directions() {
    let place = create(&test_server());
    let db = Database::open_server(address(&place)).unwrap();
    // Everything JSON can contain, also what PostgreSQL refuses in `jsonb`.
    let strange = "ä\"\\\n\0 {\"a\": 1} 🐉";
    add(&db, strange).unwrap();
    add(&db, "b").unwrap();
    db.write(|tx| {
        // Changes are visible within the transaction, in the right order.
        tx.save(&Note(3, "c".into()))?;
        tx.save(&Note(1, "a".into()))?;
        tx.delete::<Note>(2)?;
        let all: Vec<Note> = tx.all()?;
        assert_eq!(all, [Note(1, "a".into()), Note(3, "c".into())]);
        assert_eq!(tx.latest(1, |_: &Note| true)?, [Note(3, "c".into())]);
        tx.save(&Note(1, strange.into()))
    })
    .unwrap();
    let failed: anyhow::Result<()> = db.write(|tx| {
        tx.delete::<Note>(1)?;
        anyhow::bail!("stop")
    });
    assert!(failed.is_err());
    assert_eq!(notes(&db), [strange, "c"]);
    assert_eq!(saved(&place), [strange, "c"]);

    let dir = tempfile::tempdir().unwrap();
    let file = Database::open(&dir.path().join("test.redb")).unwrap();
    let export = db.export().unwrap();
    file.import(&export).unwrap();
    assert_eq!(file.export().unwrap(), export);
    // Two communities are never mixed.
    assert!(db.import(&export).is_err());
    let other = empty(&test_server());
    other.import(&export).unwrap();
    assert_eq!(other.export().unwrap(), export);
    // Going back to a backup replaces everything, also on the server.
    add(&db, "newer").unwrap();
    db.replace(&export).unwrap();
    assert_eq!(db.export().unwrap(), export);
    assert_eq!(saved(&place), [strange, "c"]);
}

#[test]
#[ignore = "needs a PostgreSQL server"]
fn only_the_last_program_writes() {
    let place = create(&test_server());
    let first = Database::open_server(address(&place)).unwrap();
    add(&first, "a").unwrap();
    // Looking at the data takes nothing away.
    assert_eq!(saved(&place), ["a"]);
    add(&first, "b").unwrap();
    let second = Database::open_server(address(&place)).unwrap();
    for _ in 0..2 {
        let error = add(&first, "lost").unwrap_err().to_string();
        assert!(error.contains("Another program"), "{error}");
    }
    add(&second, "c").unwrap();
    assert_eq!(saved(&place), ["a", "b", "c"]);
}

/// What the network between bot and server does with the next request.
const WORKS: u8 = 0;
const LOSES_REQUEST: u8 = 1;
const LOSES_ANSWER: u8 = 2;
const IS_DOWN: u8 = 3;

/// A network that breaks when the test wants it. Returns its address.
fn network(server: &str, state: &Arc<AtomicU8>) -> String {
    let target = server.split('@').next_back().unwrap();
    let target = target.split('/').next().unwrap().to_owned();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let own = listener.local_addr().unwrap().to_string();
    let address = server.replace(&target, &own);
    let state = Arc::clone(state);
    std::thread::spawn(move || {
        for bot in listener.incoming() {
            let bot = bot.unwrap();
            if state.load(Ordering::SeqCst) == IS_DOWN {
                continue;
            }
            let server = TcpStream::connect(&target).unwrap();
            for (from, to, broken) in [
                (bot.try_clone(), server.try_clone(), LOSES_REQUEST),
                (server.try_clone(), bot.try_clone(), LOSES_ANSWER),
            ] {
                let (from, to, state) = (from.unwrap(), to.unwrap(), Arc::clone(&state));
                std::thread::spawn(move || forward(from, to, broken, &state));
            }
        }
    });
    address
}

fn forward(mut from: TcpStream, mut to: TcpStream, broken: u8, state: &AtomicU8) {
    let mut buffer = [0; 65536];
    while let Ok(length @ 1..) = from.read(&mut buffer) {
        // Breaks once, and only this connection.
        let next = state.compare_exchange(broken, WORKS, Ordering::SeqCst, Ordering::SeqCst);
        if next.is_ok() || state.load(Ordering::SeqCst) == IS_DOWN {
            break;
        }
        if to.write_all(&buffer[..length]).is_err() {
            break;
        }
    }
    let _ = from.shutdown(Shutdown::Both);
    let _ = to.shutdown(Shutdown::Both);
}

#[test]
#[ignore = "needs a PostgreSQL server"]
fn a_broken_network_neither_loses_nor_repeats_changes() {
    let place = create(&test_server());
    let state = Arc::new(AtomicU8::new(WORKS));
    let db = Database::open_server(address(&network(&place, &state))).unwrap();
    add(&db, "a").unwrap();
    for (broken, text) in [(LOSES_REQUEST, "b"), (LOSES_ANSWER, "c")] {
        state.store(broken, Ordering::SeqCst);
        add(&db, text).unwrap();
        assert_eq!(state.load(Ordering::SeqCst), WORKS, "{text}");
    }
    assert_eq!(notes(&db), ["a", "b", "c"]);
    assert_eq!(saved(&place), ["a", "b", "c"]);

    // Without a server, nothing changes, but reading still works.
    state.store(IS_DOWN, Ordering::SeqCst);
    for _ in 0..2 {
        assert!(add(&db, "lost").is_err());
    }
    assert_eq!(notes(&db), ["a", "b", "c"]);
    state.store(WORKS, Ordering::SeqCst);
    add(&db, "d").unwrap();
    assert_eq!(notes(&db), ["a", "b", "c", "d"]);
    assert_eq!(saved(&place), ["a", "b", "c", "d"]);
}
