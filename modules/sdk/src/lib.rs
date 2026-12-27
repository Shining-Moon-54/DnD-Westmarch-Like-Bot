//! Everything needed to write a module for the DnD Westmarch Like Bot in Rust.
//!
//! ```ignore
//! use westmarch_module::{module, Answer, Page, Request};
//!
//! module!("module.toml", answer);
//!
//! fn answer(request: Request) -> Result<Answer, String> {
//!     Ok(Page::new(request.t("Hallo!", "Hello!")).into())
//! }
//! ```
//!
//! NOTE: A module keeps nothing in memory between two requests. Use `get` and
//! `set` for everything that has to last.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// What a person did.
#[derive(Deserialize)]
pub struct Request {
    /// ID of the button, menu or form; empty for the first page.
    pub action: String,
    /// Choices of a menu.
    pub values: Vec<String>,
    /// Entries of a form, see `field`.
    pub fields: BTreeMap<String, Vec<String>>,
    /// `de` or `en`.
    pub language: String,
    /// Seconds since 1970 in UTC. Write `<t:SECONDS>` to show a time.
    pub time: i64,
    pub person: Person,
}

#[derive(Deserialize)]
pub struct Person {
    /// Write `<@ID>` to show the name.
    pub id: String,
    pub admin: bool,
    /// Also true for administrators.
    pub moderator: bool,
    /// Also true for moderators.
    pub dm: bool,
}

impl Request {
    /// The text in the language of the server.
    pub fn t<'a>(&self, de: &'a str, en: &'a str) -> &'a str {
        if self.language == "de" {
            de
        } else {
            en
        }
    }

    /// What was entered in a field of a form; empty if nothing.
    pub fn field(&self, id: &str) -> &str {
        let values = self.fields.get(id);
        values.and_then(|v| v.first()).map_or("", |v| v.trim())
    }

    /// The choice of a menu; empty if nothing.
    pub fn choice(&self) -> &str {
        self.values.first().map_or("", String::as_str)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Page(Page),
    /// Short text in addition to the current page.
    Message(String),
    Form(Form),
}

/// Text with up to 5 buttons and 3 menus.
#[derive(Default, Serialize)]
pub struct Page {
    text: String,
    buttons: Vec<Button>,
    menus: Vec<Menu>,
}

#[derive(Serialize)]
struct Button {
    id: String,
    label: String,
    style: Style,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Primary,
    Secondary,
    Success,
    Danger,
}

#[derive(Serialize)]
struct Menu {
    id: String,
    label: String,
    options: Vec<Choice>,
}

#[derive(Serialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub description: String,
}

impl Page {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// `id` arrives as `Request::action` after a click. At most 40 characters.
    pub fn button(mut self, id: impl Into<String>, label: &str, style: Style) -> Self {
        self.buttons.push(Button {
            id: id.into(),
            label: label.into(),
            style,
        });
        self
    }

    /// Menu for one choice. Left out if there are no options; shows the first 25.
    pub fn menu(
        mut self,
        id: &str,
        label: &str,
        options: impl IntoIterator<Item = Choice>,
    ) -> Self {
        let options: Vec<_> = options.into_iter().take(25).collect();
        if !options.is_empty() {
            self.menus.push(Menu {
                id: id.into(),
                label: label.into(),
                options,
            });
        }
        self
    }
}

/// Up to 5 fields in a window of its own.
#[derive(Serialize)]
pub struct Form {
    id: String,
    title: String,
    fields: Vec<Field>,
}

#[derive(Default, Serialize)]
pub struct Field {
    pub id: String,
    pub label: String,
    pub hint: String,
    pub value: String,
    /// Several lines instead of one.
    pub long: bool,
    pub optional: bool,
}

impl Form {
    /// `id` arrives as `Request::action` after sending the form.
    pub fn new(id: &str, title: &str) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            fields: Vec::new(),
        }
    }

    pub fn field(mut self, field: Field) -> Self {
        self.fields.push(field);
        self
    }
}

impl From<Page> for Answer {
    fn from(page: Page) -> Self {
        Self::Page(page)
    }
}

impl From<Form> for Answer {
    fn from(form: Form) -> Self {
        Self::Form(form)
    }
}

// ---- Questions to the bot ---------------------------------------------------

/// Permission `characters`.
#[derive(Deserialize)]
pub struct Character {
    pub id: u64,
    pub player: String,
    pub name: String,
    pub classes: String,
    pub level: u8,
}

/// Permission `quests`.
#[derive(Deserialize)]
pub struct Quest {
    pub id: u64,
    pub dm: String,
    /// `draft`, `open` or `running`.
    pub status: String,
    pub title: String,
    pub description: String,
    pub start: i64,
    pub minutes: u32,
    pub max_players: u32,
}

/// A value stored by this module, or `None`.
pub fn get<T: DeserializeOwned>(key: &str) -> Result<Option<T>, String> {
    ask(json!({ "call": "get", "key": key }))
}

/// Store a value. It is saved at the end, together with everything else, and
/// only if the module answers without an error.
pub fn set(key: &str, value: impl Serialize) -> Result<(), String> {
    ask(json!({ "call": "set", "key": key, "value": value }))
}

pub fn delete(key: &str) -> Result<(), String> {
    set(key, Value::Null)
}

/// All stored values whose key starts with `prefix`, ordered by key.
pub fn list<T: DeserializeOwned>(prefix: &str) -> Result<Vec<(String, T)>, String> {
    #[derive(Deserialize)]
    struct Entry<T> {
        key: String,
        value: T,
    }
    let entries: Vec<Entry<T>> = ask(json!({ "call": "list", "prefix": prefix }))?;
    Ok(entries.into_iter().map(|e| (e.key, e.value)).collect())
}

/// All approved characters.
pub fn characters() -> Result<Vec<Character>, String> {
    ask(json!({ "call": "characters" }))
}

/// Current quests that the person may see.
pub fn quests() -> Result<Vec<Quest>, String> {
    ask(json!({ "call": "quests" }))
}

/// Send a private message. Needs the permission `messages`.
pub fn send(user: &str, text: &str) -> Result<(), String> {
    ask(json!({ "call": "send", "user": user, "text": text }))
}

fn ask<T: DeserializeOwned>(question: Value) -> Result<T, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Reply {
        Ok(Value),
        Error(String),
    }
    let reply = connection::call(question.to_string().into_bytes());
    match serde_json::from_slice(&reply).map_err(|e| e.to_string())? {
        Reply::Ok(value) => serde_json::from_value(value).map_err(|e| e.to_string()),
        Reply::Error(text) => Err(text),
    }
}

/// Connects the module with the bot. `$description` is the file with name,
/// version and permissions, next to `Cargo.toml`.
#[macro_export]
macro_rules! module {
    ($description:literal, $answer:path) => {
        const _: () = {
            const TEXT: &[u8] =
                include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $description));
            // The bot reads the description from this section.
            #[cfg_attr(target_arch = "wasm32", link_section = "westmarch")]
            #[used]
            static DESCRIPTION: [u8; TEXT.len()] = {
                let mut copy = [0; TEXT.len()];
                copy.copy_from_slice(TEXT);
                copy
            };

            #[no_mangle]
            extern "C" fn handle(place: *mut u8, length: usize) -> u64 {
                // SAFETY: Only the bot calls this, with memory from `alloc`.
                unsafe { $crate::connection::handle(place, length, $answer) }
            }
        };
    };
}

/// Moves JSON texts between module and bot. Used by `module!`.
#[doc(hidden)]
pub mod connection {
    use super::{json, Answer, Request};

    #[cfg(target_arch = "wasm32")]
    #[link(wasm_import_module = "westmarch")]
    extern "C" {
        #[link_name = "call"]
        fn call_bot(place: *const u8, length: usize) -> u64;
    }

    /// So that `cargo test` and editors work on a normal computer.
    #[cfg(not(target_arch = "wasm32"))]
    unsafe fn call_bot(_: *const u8, _: usize) -> u64 {
        panic!("The bot is only available inside of WebAssembly")
    }

    /// Room for a text from the bot. `take` frees it again.
    #[no_mangle]
    extern "C" fn alloc(length: usize) -> *mut u8 {
        Box::into_raw(vec![0_u8; length].into_boxed_slice()).cast()
    }

    /// # Safety
    /// Only for memory from `alloc` with the same length, and only once.
    unsafe fn take(place: *mut u8, length: usize) -> Vec<u8> {
        Box::from_raw(std::ptr::slice_from_raw_parts_mut(place, length)).into_vec()
    }

    /// Position and length share one number.
    fn pack(text: Vec<u8>) -> u64 {
        let length = text.len() as u64;
        // Not freed, because the bot still has to read it. The whole memory
        // disappears after the request.
        let place = Box::into_raw(text.into_boxed_slice()).cast::<u8>() as u64;
        place << 32 | length
    }

    pub(crate) fn call(question: Vec<u8>) -> Vec<u8> {
        // SAFETY: The bot reads the question and puts its answer into memory
        // from `alloc`.
        unsafe {
            let answer = call_bot(question.as_ptr(), question.len());
            take((answer >> 32) as *mut u8, answer as u32 as usize)
        }
    }

    /// # Safety
    /// See `take`.
    pub unsafe fn handle(
        place: *mut u8,
        length: usize,
        answer: fn(Request) -> Result<Answer, String>,
    ) -> u64 {
        // Without this, the operator would see no reason for a panic.
        std::panic::set_hook(Box::new(|info| fail(&info.to_string())));
        let request = take(place, length);
        let request = serde_json::from_slice(&request).expect("request of the bot");
        match answer(request) {
            Ok(answer) => pack(serde_json::to_vec(&answer).expect("answer as JSON")),
            Err(error) => fail(&error),
        }
    }

    /// Ends the module. The operator sees the text, and the bot saves nothing.
    fn fail(text: &str) -> ! {
        call(
            json!({ "call": "fail", "text": text })
                .to_string()
                .into_bytes(),
        );
        unreachable!("the bot does not come back from this call")
    }
}
