//! Runs modules with own code. A program is a WebAssembly file; it gets a
//! request as JSON and answers with a page, a message or a form as JSON.
//!
//! NOTE: Programs come from strangers. They have no access to files, the
//! network, the clock or other programs. All they can do is to call
//! `westmarch.call`, and `Call::answer` checks the permission for everything.
//! Each request starts from a fresh state with limited time and memory.
//!
//! Changes are collected and saved together at the end. If the program fails,
//! nothing has happened.
use crate::{
    characters::{Character, CharacterStatus},
    config::{Language, Paths},
    guild::{self, enqueue, refusal, Actor, Guild, Task},
    modules::{Installed, Kind, Package, Permission, Registry, MAX_PACKAGE_BYTES},
    store::{Read, WriteTx},
};
use anyhow::{anyhow, bail, ensure, Context, Result};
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

/// Limits for the stored data of one module.
const MAX_KEY: usize = 100;
const MAX_VALUE: usize = 64 * 1024;
const MAX_STORED: u64 = 16 * 1024 * 1024;

/// Length of button IDs. NOTE: Discord allows 100 characters including our
/// prefix and the ID of the module.
pub const MAX_ACTION: usize = 40;

/// What the person did, as sent to the program.
#[derive(Default)]
pub struct Request {
    /// ID of a button, menu or form of the module; empty for its first page.
    pub action: String,
    pub values: Vec<String>,
    pub fields: BTreeMap<String, Vec<String>>,
}

/// What the program answers.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Page(Page),
    /// Short text in addition to the current page.
    Message(String),
    Form(Form),
}

#[derive(Debug, Default, Deserialize, PartialEq)]
pub struct Page {
    pub text: String,
    #[serde(default)]
    pub buttons: Vec<Button>,
    #[serde(default)]
    pub menus: Vec<Menu>,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct Button {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub style: Style,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Primary,
    #[default]
    Secondary,
    Success,
    Danger,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct Menu {
    pub id: String,
    #[serde(default)]
    pub label: String,
    pub options: Vec<Choice>,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct Form {
    pub id: String,
    pub title: String,
    pub fields: Vec<Field>,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct Field {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub hint: String,
    #[serde(default)]
    pub value: String,
    /// Several lines instead of one.
    #[serde(default)]
    pub long: bool,
    #[serde(default)]
    pub optional: bool,
}

fn check_length(text: &str, max: usize, what: &str) -> Result<()> {
    let length = text.chars().count();
    ensure!(!text.trim().is_empty(), "{what} is empty");
    ensure!(length <= max, "{what} has more than {max} characters");
    Ok(())
}

impl Answer {
    /// Discord refuses a message completely if one part of it is not allowed.
    /// Checking here gives the author of the module a helpful error instead.
    fn check(&self) -> Result<()> {
        match self {
            Self::Message(text) => check_length(text, 1900, "The message"),
            Self::Page(page) => page.check(),
            Self::Form(form) => form.check(),
        }
    }
}

impl Page {
    fn check(&self) -> Result<()> {
        check_length(&self.text, 20_000, "The text")?;
        // Five rows: up to three menus, one or two rows of buttons.
        ensure!(self.menus.len() <= 3, "More than 3 menus");
        ensure!(self.buttons.len() <= 5, "More than 5 buttons");
        for button in &self.buttons {
            check_length(&button.id, MAX_ACTION, "The ID of a button")?;
            check_length(&button.label, 80, "The label of a button")?;
        }
        for menu in &self.menus {
            check_length(&menu.id, MAX_ACTION, "The ID of a menu")?;
            let options = menu.options.len();
            ensure!((1..=25).contains(&options), "A menu needs 1 to 25 options");
            for option in &menu.options {
                check_length(&option.value, 100, "The value of an option")?;
                check_length(&option.label, 100, "The label of an option")?;
            }
        }
        let ids = self.buttons.iter().map(|b| &b.id);
        all_different(ids.chain(self.menus.iter().map(|m| &m.id)))?;
        for menu in &self.menus {
            all_different(menu.options.iter().map(|o| &o.value))?;
        }
        Ok(())
    }
}

impl Form {
    fn check(&self) -> Result<()> {
        check_length(&self.id, MAX_ACTION, "The ID of the form")?;
        check_length(&self.title, 45, "The title of the form")?;
        let fields = self.fields.len();
        ensure!((1..=5).contains(&fields), "A form needs 1 to 5 fields");
        for field in &self.fields {
            check_length(&field.id, MAX_ACTION, "The ID of a field")?;
            check_length(&field.label, 45, "The label of a field")?;
            let hint = field.hint.chars().count();
            ensure!(hint <= 100, "A hint has more than 100 characters");
            let value = field.value.chars().count();
            ensure!(value <= 4000, "A value has more than 4000 characters");
        }
        all_different(self.fields.iter().map(|f| &f.id))
    }
}

fn all_different<'a>(ids: impl Iterator<Item = &'a String>) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        ensure!(seen.insert(id), "The ID \"{id}\" is used twice");
    }
    Ok(())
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
                Ok(characters.iter().map(character_json).collect())
            }
            Question::Quests => {
                self.require(Permission::Quests)?;
                let quests = self.guild.quests(&self.actor)?;
                // NOTE: Applications and hidden warnings are private.
                let quests = quests.iter().map(|quest| {
                    json!({
                        "id": quest.id,
                        "dm": quest.dm.to_string(),
                        "status": quest.status,
                        "title": quest.info.title,
                        "description": quest.info.description,
                        "start": quest.info.start,
                        "minutes": quest.info.minutes,
                        "max_players": quest.info.max_players,
                    })
                });
                Ok(quests.collect())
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
            // Has already ended the program in `answer_program`.
            Question::Fail { text } => bail!("{text}"),
        }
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
        if self.writes.is_empty() && self.messages.is_empty() {
            return Ok(());
        }
        self.guild.db.write(|tx| {
            save_data(tx, &self.module, self.writes)?;
            for (user, text) in self.messages {
                enqueue(tx, Task::Notify { user, text })?;
            }
            Ok(())
        })
    }
}

fn character_json(character: &Character) -> Value {
    json!({
        "id": character.id,
        "player": character.owner.to_string(),
        "name": character.name,
        "classes": character.classes,
        "level": character.level,
    })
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
            "person": {
                // As text, because many languages cannot hold such numbers.
                "id": actor.user.to_string(),
                "admin": actor.admin,
                "moderator": actor.is_moderator(&settings),
                "dm": actor.is_dm(&settings),
            },
        });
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
