//! Modules with own code: what they can do, and above all what they cannot.
//! The programs are written in WebAssembly text, so that each one contains
//! only what the test is about.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use westmarch_core::{
    config::Paths,
    guild::{Actor, Guild, Task},
    modules::{Installed, ModuleStore},
    programs::{Answer, Programs, Request},
};

const PLAYER: u64 = 5;

struct World {
    paths: Paths,
    store: ModuleStore,
    guild: Arc<Guild>,
    programs: Programs,
    _dir: tempfile::TempDir,
}

/// Description of a test module, as contained in its file.
fn description(more: &str) -> String {
    format!(
        "schema_version = 1\ncore_api = 2\nkind = \"program\"\nid = \"test\"\nversion = \"0.1.0\"\n\
         title_de = \"Prüfling\"\ntitle_en = \"Test\"\nbody_de = \"Text\"\nbody_en = \"Text\"\n{more}"
    )
}

/// Text for WebAssembly: quotes and other special characters as `\xx`.
fn escaped(text: &str) -> String {
    text.bytes().map(|b| format!("\\{b:02x}")).collect()
}

/// A program with working memory management and the given code of `handle`,
/// which finds `question` at 16 and `answer` at 4096.
fn program(more: &str, question: &Value, answer: &Value, code: &str) -> Vec<u8> {
    let (question, answer) = (question.to_string(), answer.to_string());
    let code = code
        .replace("QUESTION", &question.len().to_string())
        .replace("ANSWER", &answer.len().to_string());
    let text = format!(
        r#"(module
            (@custom "westmarch" "{}")
            (import "westmarch" "call" (func $call (param i32 i32) (result i64)))
            (memory (export "memory") 2)
            (global $free (mut i32) (i32.const 65536))
            (data (i32.const 16) "{}")
            (data (i32.const 4096) "{}")
            (func (export "alloc") (param $length i32) (result i32)
                (local $place i32)
                (local.set $place (global.get $free))
                (global.set $free (i32.add (global.get $free) (local.get $length)))
                (local.get $place))
            (func (export "handle") (param i32 i32) (result i64)
                {code}))"#,
        escaped(&description(more)),
        escaped(&question),
        escaped(&answer),
    );
    wat::parse_str(text).unwrap()
}

/// Asks one question and ignores the reply.
const ASK: &str = "(drop (call $call (i32.const 16) (i32.const QUESTION)))";
/// Returns the prepared answer: 4096 * 2^32 + length.
const DONE: &str = "(i64.add (i64.const 17592186044416) (i64.const ANSWER))";
/// Asks one question and leaves position and length of the reply.
const REPLY: &str = "(call $call (i32.const 16) (i32.const QUESTION))";

fn hello() -> Value {
    json!({ "message": "Hallo" })
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        Self {
            store: ModuleStore::new(paths.clone()),
            guild: Arc::new(Guild::open(&paths.database()).unwrap()),
            programs: Programs::new(paths.clone()).unwrap(),
            paths,
            _dir: dir,
        }
    }

    fn install(&self, raw: &[u8]) -> anyhow::Result<Installed> {
        self.store.install(raw, &hex::encode(Sha256::digest(raw)))
    }

    /// Install, enable and ask for the first page.
    fn run(&self, raw: &[u8]) -> anyhow::Result<Answer> {
        if self.store.get("test")?.is_some() {
            self.store.set_enabled("test", false)?;
            self.store.remove("test")?;
        }
        self.install(raw)?;
        self.store.set_enabled("test", true)?;
        self.again()
    }

    fn again(&self) -> anyhow::Result<Answer> {
        let module = self.store.get("test")?.unwrap();
        let player = Actor {
            user: PLAYER,
            ..Actor::default()
        };
        self.programs
            .run(&self.guild, &player, &module, Request::default())
    }

    /// Whether there is a value, seen by a program that fails without one.
    fn stored(&self, key: &str) -> bool {
        let question = json!({ "call": "get", "key": key });
        // `{"ok":null}` has 11 characters, everything else is longer.
        let code = format!(
            "(if (i64.eq (i64.and {REPLY} (i64.const 0xffffffff)) (i64.const 11)) (then unreachable)) {DONE}"
        );
        self.run(&program("", &question, &hello(), &code)).is_ok()
    }

    fn messages(&self) -> Vec<(u64, String)> {
        let tasks = self.guild.pending_tasks().unwrap();
        let tasks = tasks.into_iter().filter_map(|queued| match queued.task {
            Task::Notify { user, text } => Some((user, text)),
            _ => None,
        });
        tasks.collect()
    }
}

#[test]
fn a_program_answers_with_pages_messages_and_forms() {
    let world = World::new();
    let answer = world.run(&program("", &json!(0), &hello(), DONE)).unwrap();
    assert_eq!(answer, Answer::Message("Hallo".into()));

    let page = json!({ "page": { "text": "Seite", "buttons": [{ "id": "a", "label": "A" }] } });
    let answer = world.run(&program("", &json!(0), &page, DONE)).unwrap();
    assert!(matches!(answer, Answer::Page(page) if page.buttons[0].id == "a"));

    // Discord would refuse these answers.
    let long = "x".repeat(41);
    for wrong in [
        json!({ "page": { "text": "" } }),
        json!({ "page": { "text": "T", "buttons": [{ "id": long, "label": "A" }] } }),
        json!({ "page": { "text": "T", "menus": [{ "id": "a", "options": [] }] } }),
        json!({ "page": { "text": "T", "buttons": [
            { "id": "a", "label": "A" }, { "id": "a", "label": "B" }] } }),
        json!({ "form": { "id": "f", "title": "F", "fields": [] } }),
        json!({ "other": 1 }),
    ] {
        assert!(world.run(&program("", &json!(0), &wrong, DONE)).is_err());
    }
}

#[test]
fn harmful_programs_are_stopped() {
    let world = World::new();
    let grow = "(if (i32.eq (memory.grow (i32.const 1000)) (i32.const -1)) (then unreachable))";
    for code in [
        "(loop $forever (br $forever)) unreachable".to_owned(),
        // Memory without end. Growing by 62 MiB is refused.
        format!("{grow} {DONE}"),
        // Answers that are outside of the memory or far too long.
        "(i64.const -1)".into(),
        "(i64.const 0xffffffff)".into(),
        // Questions without end.
        format!("(loop $forever {ASK} (br $forever)) unreachable"),
        "(drop (call $call (i32.const -1) (i32.const -1))) unreachable".into(),
    ] {
        let raw = program("", &json!({ "call": "get", "key": "a" }), &hello(), &code);
        let started = std::time::Instant::now();
        let error = world.run(&raw).unwrap_err().to_string();
        assert!(error.contains("module has an error"), "{error}");
        assert!(started.elapsed().as_secs() < 20, "{code}");
    }
}

#[test]
fn programs_reach_nothing_but_the_bot() {
    let world = World::new();
    let text = format!(
        r#"(module (@custom "westmarch" "{}")
            (import "wasi_snapshot_preview1" "fd_write"
                (func (param i32 i32 i32 i32) (result i32)))
            (memory (export "memory") 1))"#,
        escaped(&description(""))
    );
    assert!(world.run(&wat::parse_str(text).unwrap()).is_err());
}

#[test]
fn permissions_are_checked_for_every_call() {
    let world = World::new();
    let send = json!({ "call": "send", "user": "7", "text": "Hallo" });
    let code = format!("{ASK} {DONE}");
    world.run(&program("", &send, &hello(), &code)).unwrap();
    assert!(world.messages().is_empty());

    let allowed = "permissions = [\"messages\"]";
    world
        .run(&program(allowed, &send, &hello(), &code))
        .unwrap();
    // The message names the module, so it cannot pretend to be the bot.
    let expected = (7, "**Prüfling**\nHallo".to_owned());
    assert_eq!(world.messages(), [expected]);
}

#[test]
fn changes_are_saved_together_or_not_at_all() {
    let world = World::new();
    let set = json!({ "call": "set", "key": "note", "value": { "a": 1 } });
    let fails = program("", &set, &hello(), &format!("{ASK} unreachable"));
    assert!(world.run(&fails).is_err());
    assert!(!world.stored("note"));
    let works = program("", &set, &hello(), &format!("{ASK} {DONE}"));
    world.run(&works).unwrap();
    // Also after removing and installing the module again.
    assert!(world.stored("note"));

    let delete = json!({ "call": "set", "key": "note", "value": null });
    let works = program("", &delete, &hello(), &format!("{ASK} {DONE}"));
    world.run(&works).unwrap();
    assert!(!world.stored("note"));
}

#[test]
fn only_the_checked_file_runs() {
    let world = World::new();
    let raw = program("", &json!(0), &hello(), DONE);
    let installed = world.install(&raw).unwrap();
    // Not before an administrator has enabled it.
    assert!(world.again().is_err());
    world.store.set_enabled("test", true).unwrap();
    let file = world.paths.program(&installed.sha256);
    std::fs::write(&file, program("", &json!(1), &hello(), DONE)).unwrap();
    assert!(world.again().is_err());
    std::fs::write(&file, &raw).unwrap();
    assert!(world.again().is_ok());

    // Removing the module removes its file.
    world.store.set_enabled("test", false).unwrap();
    world.store.remove("test").unwrap();
    assert!(!file.exists());
}

#[test]
fn packages_must_match_their_description() {
    let world = World::new();
    // A program needs a description, and only programs can be programs.
    assert!(world.install(b"\0asm\x01\0\0\0").is_err());
    assert!(world.install(description("").as_bytes()).is_err());
    // Cut off in the middle of the description.
    let raw = program("", &json!(0), &hello(), DONE);
    assert!(world.install(&raw[..60]).is_err());
    let unknown = program("permissions = [\"everything\"]", &json!(0), &hello(), DONE);
    assert!(world.install(&unknown).is_err());
}
