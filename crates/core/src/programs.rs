//! Runs modules with own code. A program is a WebAssembly file; it gets a
//! request as JSON and answers with a page, a message, a form or a wish to load
//! something as JSON (`answer`).
//!
//! NOTE: Programs come from strangers. They have no access to files, the
//! network, the clock or other programs. All they can do is to call
//! `westmarch.call`, where `Call::answer` checks the permission for everything,
//! and to wish for a download, which `Call::check_load` checks.
//! Each request starts from a fresh state with limited time and memory.
//!
//! Changes are collected and saved together at the end. If the program fails,
//! nothing has happened.
mod answer;
mod goods;
mod timers;

pub use answer::{Answer, Button, Choice, Field, Form, Load, Menu, Page, Style};
pub use timers::Timer;

use crate::{
    characters::{Character, CharacterStatus},
    config::{Language, Paths},
    economy::Good,
    guild::{self, enqueue, refusal, Actor, Guild, Refusal, Task, Time},
    modules::{Installed, Kind, Package, Permission, Registry, MAX_PACKAGE_BYTES},
    settings::{ModuleSettings, Settings},
    store::{Read, WriteTx},
    summary,
};
use answer::{check_length, MAX_ACTION};
use anyhow::{anyhow, bail, ensure, Context, Result};
use goods::Move;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    io::Read as _,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use wasmtime::{
    Caller, Config, Engine, InstancePre, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder,
};

/// NOTE: Discord waits three seconds. The number of instructions stops endless
/// loops; the time limit covers the work done by the bot for the program.
const MAX_INSTRUCTIONS: u64 = 500_000_000;
const MAX_TIME: Duration = Duration::from_secs(2);
const MAX_MEMORY: usize = 32 * 1024 * 1024;
const MAX_CALLS: usize = 1000;
/// Largest JSON text in one direction.
const MAX_MESSAGE: usize = 1024 * 1024;
const MAX_PRIVATE_MESSAGES: usize = 20;
const MAX_POSTS: usize = 3;

/// Limits for the stored data of one module.
const MAX_KEY: usize = 100;
const MAX_VALUE: usize = 64 * 1024;
const MAX_STORED: u64 = 16 * 1024 * 1024;

/// What the person did, as sent to the program.
#[derive(Default)]
pub struct Request {
    /// ID of a button, menu or form of the module; empty for its first page.
    pub action: String,
    pub values: Vec<String>,
    pub fields: BTreeMap<String, Vec<String>>,
    /// What was loaded, if the program has wished for it before.
    pub reply: Option<Reply>,
    /// Nobody has clicked, a timer of the program has run out.
    pub by_timer: bool,
}

/// Result of a download.
#[derive(Serialize)]
pub struct Reply {
    /// HTTP status, for example 200; 0 if there was no answer.
    pub status: u16,
    pub text: String,
}

/// What a program can ask the bot for.
#[derive(Deserialize)]
#[serde(tag = "call", rename_all = "snake_case")]
enum Question {
    Get {
        key: String,
    },
    /// `null` deletes the value.
    Set {
        key: String,
        value: Value,
    },
    /// All values whose key starts with the text.
    List {
        #[serde(default)]
        prefix: String,
    },
    Characters,
    Quests,
    Send {
        user: String,
        text: String,
    },
    /// Public message in the channel that an administrator has chosen.
    Post {
        text: String,
    },
    Currencies,
    Items,
    /// What the person or one of their characters owns.
    Goods {
        #[serde(default)]
        character: Option<u64>,
    },
    Give {
        user: String,
        #[serde(default)]
        character: Option<u64>,
        good: Good,
        amount: u64,
        #[serde(default)]
        note: String,
    },
    /// Only from the person who has clicked. Answers whether it was enough.
    Take {
        #[serde(default)]
        character: Option<u64>,
        good: Good,
        amount: u64,
        #[serde(default)]
        note: String,
    },
    /// Ask the program again at this time; without a time, the timer is removed.
    Timer {
        action: String,
        time: Option<Time>,
    },
    /// A random number from 0 to below the limit.
    Random {
        limit: u32,
    },
    /// End with an error, which only the operator sees. Nothing is saved.
    Fail {
        text: String,
    },
}

#[derive(Serialize, Deserialize)]
struct Stored {
    key: String,
    value: Value,
}

fn storage_key(module: &str, key: &str) -> String {
    format!("module-data/{module}/{key}")
}

/// One running request.
struct Call {
    guild: Arc<Guild>,
    actor: Actor,
    module: String,
    title: String,
    permissions: std::collections::BTreeSet<Permission>,
    started: Instant,
    calls: usize,
    /// Own data to be saved at the end; `None` deletes.
    writes: BTreeMap<String, Option<Value>>,
    messages: Vec<(u64, String)>,
    posts: Vec<String>,
    moves: Vec<Move>,
    /// By action; `None` removes.
    timers: BTreeMap<String, Option<Time>>,
    by_timer: bool,
    settings: Arc<Settings>,
    limits: StoreLimits,
}

impl Call {
    fn require(&self, permission: Permission) -> Result<()> {
        ensure!(
            self.permissions.contains(&permission),
            "The module does not have the permission {permission:?}"
        );
        Ok(())
    }

    /// NOTE: The only way out of the program. Check the permission for
    /// everything that is not the module's own data.
    fn answer(&mut self, question: Question) -> Result<Value> {
        match question {
            Question::Get { key } => self.get(&key),
            Question::Set { key, value } => self.set(key, value),
            Question::List { prefix } => self.list(&prefix),
            Question::Characters => {
                self.require(Permission::Characters)?;
                let mut characters: Vec<Character> = self.guild.db.read(Read::all)?;
                characters.retain(|c| c.status == CharacterStatus::Approved);
                Ok(characters.iter().map(summary::character).collect())
            }
            Question::Quests => {
                self.require(Permission::Quests)?;
                let quests = self.guild.quests(&self.actor)?;
                Ok(quests.iter().map(summary::quest).collect())
            }
            Question::Send { user, text } => {
                self.require(Permission::Messages)?;
                let user = user.parse().context("Invalid user")?;
                check_length(&text, 1500, "The message")?;
                ensure!(
                    self.messages.len() < MAX_PRIVATE_MESSAGES,
                    "Too many messages for one request"
                );
                // The title shows who is speaking, so that no module can
                // pretend to be the bot.
                self.messages
                    .push((user, format!("**{}**\n{text}", self.title)));
                Ok(Value::Null)
            }
            Question::Post { text } => self.post(&text),
            Question::Currencies => self.currencies(),
            Question::Items => self.items(),
            Question::Goods { character } => self.goods(character),
            Question::Give {
                user,
                character,
                good,
                amount,
                note,
            } => {
                let user = user.parse().context("Invalid user")?;
                self.give(user, character, good, amount, &note)
            }
            Question::Take {
                character,
                good,
                amount,
                note,
            } => self.take(character, good, amount, &note),
            Question::Timer { action, time } => self.set_timer(action, time),
            Question::Random { limit } => {
                ensure!(limit > 0, "The limit must be larger than 0");
                // 64 bits for a small range: no number is noticeably more likely.
                Ok(json!(OsRng.next_u64() % u64::from(limit)))
            }
            // Has already ended the program in `answer_program`.
            Question::Fail { text } => bail!("{text}"),
        }
    }

    fn module_settings(&self) -> ModuleSettings {
        self.settings.module(&self.module)
    }

    fn post(&mut self, text: &str) -> Result<Value> {
        self.require(Permission::Posts)?;
        check_length(text, 1800, "The post")?;
        ensure!(
            self.module_settings().channel.is_some(),
            "An administrator has to choose a channel for this module first"
        );
        ensure!(
            self.posts.len() < MAX_POSTS,
            "Too many posts for one request"
        );
        self.posts.push(format!("**{}**\n{text}", self.title));
        Ok(Value::Null)
    }

    /// NOTE: D&D Beyond is contacted only when somebody asks for it (decision
    /// of the owner), so a timer cannot do it.
    fn check_load(&self, load: &Load) -> Result<()> {
        if load.is_for_beyond() {
            self.require(Permission::Beyond)?;
            ensure!(!self.by_timer, "A timer cannot load from D&D Beyond");
            return Ok(());
        }
        self.require(Permission::Website)?;
        ensure!(
            self.module_settings().website.is_some(),
            "An administrator has to enter a website for this module first"
        );
        Ok(())
    }

    fn get(&self, key: &str) -> Result<Value> {
        if let Some(value) = self.writes.get(key) {
            return Ok(value.clone().unwrap_or_default());
        }
        let key = storage_key(&self.module, key);
        let stored = self.guild.db.read(|tx| tx.raw(&key))?;
        Ok(match stored {
            Some(bytes) => serde_json::from_slice::<Stored>(&bytes)?.value,
            None => Value::Null,
        })
    }

    fn set(&mut self, key: String, value: Value) -> Result<Value> {
        ensure!(
            (1..=MAX_KEY).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic()),
            "Keys need 1 to {MAX_KEY} characters without spaces and umlauts"
        );
        ensure!(
            serde_json::to_vec(&value)?.len() <= MAX_VALUE,
            "A value is larger than {MAX_VALUE} bytes"
        );
        let value = (!value.is_null()).then_some(value);
        self.writes.insert(key, value);
        Ok(Value::Null)
    }

    fn list(&self, prefix: &str) -> Result<Value> {
        let start = storage_key(&self.module, prefix);
        let mut found = BTreeMap::new();
        for bytes in self.guild.db.read(|tx| tx.raw_all(&start))? {
            let stored: Stored = serde_json::from_slice(&bytes)?;
            found.insert(stored.key, stored.value);
        }
        for (key, value) in &self.writes {
            if !key.starts_with(prefix) {
                continue;
            }
            match value {
                Some(value) => found.insert(key.clone(), value.clone()),
                None => found.remove(key),
            };
        }
        let found = found.into_iter();
        Ok(found
            .map(|(key, value)| json!({ "key": key, "value": value }))
            .collect())
    }

    /// Save everything the program has decided.
    fn finish(self) -> Result<()> {
        let nothing = self.writes.is_empty()
            && self.messages.is_empty()
            && self.posts.is_empty()
            && self.moves.is_empty()
            && self.timers.is_empty();
        if nothing {
            return Ok(());
        }
        let channel = self.module_settings().channel;
        self.guild.db.write(|tx| {
            goods::save(tx, self.actor.user, self.moves)?;
            timers::save(tx, &self.module, self.timers)?;
            save_data(tx, &self.module, self.writes)?;
            for (user, text) in self.messages {
                enqueue(tx, Task::Notify { user, text })?;
            }
            for text in self.posts {
                let channel = channel.context("No channel")?;
                enqueue(tx, Task::Post { channel, text })?;
            }
            Ok(())
        })
    }
}

/// The used space is counted along, because adding it up would mean to read
/// all data of the module for every change.
fn save_data(
    tx: &mut WriteTx,
    module: &str,
    writes: BTreeMap<String, Option<Value>>,
) -> Result<()> {
    let counter = format!("meta/module-size/{module}");
    let mut size: u64 = match tx.raw(&counter)? {
        Some(bytes) => serde_json::from_slice(&bytes)?,
        None => 0,
    };
    for (key, value) in writes {
        let place = storage_key(module, &key);
        let old = tx.raw(&place)?.map_or(0, |bytes| bytes.len());
        let new = match value {
            Some(value) => Some(serde_json::to_vec(&Stored { key, value })?),
            None => None,
        };
        size = size.saturating_sub(old as u64) + new.as_ref().map_or(0, Vec::len) as u64;
        tx.put_raw(&place, new.as_deref())?;
    }
    ensure!(size <= MAX_STORED, "The module has used up its storage");
    tx.put_raw(&counter, Some(&serde_json::to_vec(&size)?))
}

/// A checked and translated program, ready to start.
struct Ready {
    start: InstancePre<Call>,
    /// Held during a request. NOTE: Without it, two people could read the same
    /// value at the same time, and one of their changes would be lost.
    order: Mutex<()>,
}

/// All programs in memory, by checksum.
pub struct Programs {
    paths: Paths,
    engine: Engine,
    ready: Mutex<HashMap<String, Arc<Ready>>>,
}

impl Programs {
    pub fn new(paths: Paths) -> Result<Self> {
        let mut config = Config::new();
        config.consume_fuel(true);
        Ok(Self {
            paths,
            engine: Engine::new(&config).map_err(program_error)?,
            ready: Mutex::default(),
        })
    }

    fn ready(&self) -> MutexGuard<'_, HashMap<String, Arc<Ready>>> {
        self.ready.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Translate all enabled programs in advance, so that the first request
    /// does not have to wait, and forget the others.
    pub fn prepare(&self, registry: &Registry) {
        let programs = registry.modules.values();
        let enabled: Vec<_> = programs
            .filter(|m| m.enabled && m.package.kind == Kind::Program)
            .collect();
        self.ready()
            .retain(|sha256, _| enabled.iter().any(|m| m.sha256 == *sha256));
        for module in enabled {
            if let Err(error) = self.load(module) {
                report(&module.package, &error);
            }
        }
    }

    fn load(&self, module: &Installed) -> Result<Arc<Ready>> {
        if let Some(ready) = self.ready().get(&module.sha256) {
            return Ok(Arc::clone(ready));
        }
        let file = std::fs::File::open(self.paths.program(&module.sha256))?;
        let mut code = Vec::new();
        file.take(MAX_PACKAGE_BYTES as u64 + 1)
            .read_to_end(&mut code)?;
        // NOTE: The file could have been changed since the installation.
        if hex::encode(Sha256::digest(&code)) != module.sha256 {
            bail!("The file of the module has been changed");
        }
        let program = Module::from_binary(&self.engine, &code).map_err(program_error)?;
        let mut linker = Linker::new(&self.engine);
        linker
            .func_wrap("westmarch", "call", from_program)
            .map_err(program_error)?;
        // Fails if the program wants anything else, such as access to files.
        let start = linker.instantiate_pre(&program).map_err(program_error)?;
        let order = Mutex::new(());
        let ready = Arc::new(Ready { start, order });
        self.ready()
            .insert(module.sha256.clone(), Arc::clone(&ready));
        Ok(ready)
    }

    /// Let an enabled module answer a request.
    pub fn run(
        &self,
        guild: &Arc<Guild>,
        actor: &Actor,
        module: &Installed,
        request: Request,
    ) -> Result<Answer> {
        self.try_run(guild, actor, module, request)
            .map_err(|error| {
                // Two people were faster than the check of the program, for
                // example: they paid at the same time from one account.
                if error.is::<Refusal>() {
                    return error;
                }
                report(&module.package, &error);
                refusal(
                    "Dieses Modul hat einen Fehler. Es wurde nichts verändert.",
                    "This module has an error. Nothing was changed.",
                )
            })
    }

    fn try_run(
        &self,
        guild: &Arc<Guild>,
        actor: &Actor,
        module: &Installed,
        request: Request,
    ) -> Result<Answer> {
        ensure!(module.enabled, "The module is not enabled");
        let ready = self.load(module)?;
        let _order = ready.order.lock().unwrap_or_else(PoisonError::into_inner);

        let settings = guild.settings();
        let input = json!({
            "action": request.action,
            "values": request.values,
            "fields": request.fields,
            "language": settings.language.text("de", "en"),
            "time": guild::now(),
            "reply": request.reply,
            "timer": request.by_timer,
            "person": {
                // As text, because many languages cannot hold such numbers.
                "id": actor.user.to_string(),
                "admin": actor.admin,
                "moderator": actor.is_moderator(&settings),
                "dm": actor.is_dm(&settings),
            },
        });
        // The timer is used up, unless the program sets it again.
        let is_due = request.by_timer && request.reply.is_none();
        let timers = is_due.then(|| (request.action.clone(), None));
        let call = Call {
            guild: Arc::clone(guild),
            actor: actor.clone(),
            module: module.package.id.clone(),
            title: module.package.title(settings.language).to_owned(),
            permissions: module.package.permissions.clone(),
            started: Instant::now(),
            calls: 0,
            writes: BTreeMap::new(),
            messages: Vec::new(),
            posts: Vec::new(),
            moves: Vec::new(),
            timers: timers.into_iter().collect(),
            by_timer: request.by_timer,
            settings,
            limits: StoreLimitsBuilder::new()
                .memory_size(MAX_MEMORY)
                .instances(1)
                .memories(1)
                .tables(4)
                .table_elements(100_000)
                .build(),
        };
        let mut store = Store::new(&self.engine, call);
        store.limiter(|call| &mut call.limits);
        store.set_fuel(MAX_INSTRUCTIONS).map_err(program_error)?;
        let output = execute(&ready.start, &mut store, &serde_json::to_vec(&input)?)?;
        // NOTE: Only the position. The original error could quote what a user
        // has typed.
        let answer: Answer = serde_json::from_slice(&output).map_err(|error| {
            let (line, column) = (error.line(), error.column());
            anyhow!("The answer has an unknown format at line {line}, column {column}")
        })?;
        answer.check()?;
        if let Answer::Load(load) = &answer {
            store.data().check_load(load)?;
        }
        store.into_data().finish()?;
        Ok(answer)
    }
}

/// NOTE: The text comes from a stranger and is shown in the terminal. Control
/// characters could move the cursor or fake other output.
fn one_line(text: &str) -> String {
    let text = text.chars().take(300);
    text.map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// NOTE: Printed for the operator. The guide tells authors not to put anything
/// into errors that a user has typed.
fn report(package: &Package, error: &anyhow::Error) {
    eprintln!("Module {} failed: {error:#}", package.id);
}

fn program_error(error: wasmtime::Error) -> anyhow::Error {
    // The other texts are only a list of addresses.
    anyhow!("{}", one_line(&error.root_cause().to_string()))
}

/// Hand over the request and fetch the answer.
fn execute(start: &InstancePre<Call>, store: &mut Store<Call>, input: &[u8]) -> Result<Vec<u8>> {
    let instance = start.instantiate(&mut *store).map_err(program_error)?;
    let memory = instance
        .get_memory(&mut *store, "memory")
        .context("The program does not export its memory")?;
    let alloc = instance
        .get_typed_func::<u32, u32>(&mut *store, "alloc")
        .map_err(program_error)?;
    let handle = instance
        .get_typed_func::<(u32, u32), u64>(&mut *store, "handle")
        .map_err(program_error)?;
    let length = u32::try_from(input.len())?;
    let place = alloc.call(&mut *store, length).map_err(program_error)?;
    memory.write(&mut *store, place as usize, input)?;
    let output = handle
        .call(&mut *store, (place, length))
        .map_err(program_error)?;
    let (place, length) = unpack(output);
    Ok(read_memory(memory.data(&*store), place, length)?.to_vec())
}

/// Position and length share one number, because functions return only one.
fn pack(place: u32, length: u32) -> u64 {
    u64::from(place) << 32 | u64::from(length)
}

#[allow(clippy::cast_possible_truncation)] // Splits the number on purpose.
fn unpack(both: u64) -> (u32, u32) {
    ((both >> 32) as u32, both as u32)
}

/// NOTE: The numbers come from the program and can be wrong on purpose.
fn read_memory(memory: &[u8], place: u32, length: u32) -> Result<&[u8]> {
    let (place, length) = (place as usize, length as usize);
    ensure!(length <= MAX_MESSAGE, "A message is too large");
    memory
        .get(place..place + length)
        .context("A message is outside of the memory")
}

/// `westmarch.call`: a question of the running program.
fn from_program(mut caller: Caller<'_, Call>, place: u32, length: u32) -> wasmtime::Result<u64> {
    let result = answer_program(&mut caller, place, length);
    // An error here ends the program.
    result.map_err(|error| wasmtime::Error::msg(format!("{error:#}")))
}

fn answer_program(caller: &mut Caller<'_, Call>, place: u32, length: u32) -> Result<u64> {
    let memory: Memory = caller
        .get_export("memory")
        .and_then(wasmtime::Extern::into_memory)
        .context("The program does not export its memory")?;
    let question = serde_json::from_slice(read_memory(memory.data(&*caller), place, length)?);
    let call = caller.data_mut();
    call.calls += 1;
    ensure!(call.calls <= MAX_CALLS, "Too many calls");
    ensure!(
        call.started.elapsed() < MAX_TIME,
        "The module took too long"
    );
    // The program learns why something was refused and can react to it.
    let answer = match question {
        Ok(Question::Fail { text }) => bail!("{text}"),
        Ok(question) => call.answer(question),
        Err(error) => Err(anyhow!("Unknown call: {error}")),
    };
    let answer = match answer {
        Ok(value) => json!({ "ok": value }),
        Err(error) => json!({ "error": format!("{error:#}") }),
    };
    let answer = serde_json::to_vec(&answer)?;
    ensure!(answer.len() <= MAX_MESSAGE, "An answer is too large");
    let length = u32::try_from(answer.len())?;
    let alloc = caller
        .get_export("alloc")
        .and_then(wasmtime::Extern::into_func)
        .context("The program does not export alloc")?
        .typed::<u32, u32>(&*caller)
        .map_err(program_error)?;
    let place = alloc.call(&mut *caller, length).map_err(program_error)?;
    memory.write(&mut *caller, place as usize, &answer)?;
    Ok(pack(place, length))
}

impl Package {
    /// The permissions as a list for administrators.
    pub fn permission_list(&self, lang: Language) -> String {
        let lines = self
            .permissions
            .iter()
            .map(|p| format!("\n- {}", p.text(lang)));
        lines.collect()
    }
}
