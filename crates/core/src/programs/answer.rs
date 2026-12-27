//! What a program answers, and whether Discord would accept it.
use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::Value;

/// Length of button IDs. NOTE: Discord allows 100 characters including our
/// prefix and the ID of the module.
pub const MAX_ACTION: usize = 40;

/// What the program answers.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Page(Page),
    /// Short text in addition to the current page.
    Message(String),
    Form(Form),
    /// Load something from the internet, then ask the program again.
    Load(Load),
}

/// NOTE: The program does not get a network connection. The bot decides whether
/// the address is allowed, and loads it (`discord/module_loads.rs`).
#[derive(Debug, Deserialize, PartialEq)]
pub struct Load {
    /// An address of D&D Beyond that starts with `https://`, or a path on the
    /// website that an administrator has entered for this module.
    pub address: String,
    /// `Request::action` for the request with the result.
    pub action: String,
    /// Sent to the website as JSON (POST). Without it, the bot only reads.
    #[serde(default)]
    pub body: Option<Value>,
    /// Sent to the website as `Authorization: Bearer …`.
    #[serde(default)]
    pub key: Option<String>,
}

impl Load {
    /// The other addresses are paths on the website of the module.
    pub fn is_for_beyond(&self) -> bool {
        self.address.starts_with("https://")
    }

    fn check(&self) -> Result<()> {
        check_length(&self.address, 2000, "The address")?;
        check_length(&self.action, MAX_ACTION, "The action after loading")?;
        // NOTE: Nothing may leave the bot in this direction.
        let sends = self.body.is_some() || self.key.is_some();
        ensure!(
            !(sends && self.is_for_beyond()),
            "D&D Beyond is only for reading"
        );
        Ok(())
    }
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

pub(super) fn check_length(text: &str, max: usize, what: &str) -> Result<()> {
    let length = text.chars().count();
    ensure!(!text.trim().is_empty(), "{what} is empty");
    ensure!(length <= max, "{what} has more than {max} characters");
    Ok(())
}

impl Answer {
    /// Discord refuses a message completely if one part of it is not allowed.
    /// Checking here gives the author of the module a helpful error instead.
    pub(super) fn check(&self) -> Result<()> {
        match self {
            Self::Message(text) => check_length(text, 1900, "The message"),
            Self::Page(page) => page.check(),
            Self::Form(form) => form.check(),
            Self::Load(load) => load.check(),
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
