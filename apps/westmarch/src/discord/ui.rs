//! Building blocks for messages, buttons, menus and forms, and reading what
//! users entered. Knows nothing about characters or quests.
use super::ai::Task;
use anyhow::Result;
use std::{cell::RefCell, collections::HashMap, sync::Arc};
use twilight_model::{
    application::interaction::{
        modal::{ModalInteractionComponent, ModalInteractionData},
        Interaction, InteractionData,
    },
    channel::message::{
        component::{
            ActionRow, Button, ButtonStyle, Component, SelectDefaultValue, SelectMenu,
            SelectMenuOption, SelectMenuType, TextDisplay, TextInput, TextInputStyle,
        },
        AllowedMentions, MessageFlags,
    },
    guild::Permissions,
    http::{
        attachment::Attachment,
        interaction::{InteractionResponse, InteractionResponseData, InteractionResponseType},
    },
};
use twilight_util::builder::message::LabelBuilder;
use westmarch_core::{
    beyond::character_id,
    config::Language,
    guild::{refusal, require_right, Actor, Guild},
    maps::MapTarget,
    programs::Load,
    settings::{Right, Settings},
};

/// Discord limits: entries per menu, characters per label, buttons per row.
pub const MAX_ENTRIES: usize = 25;
const MAX_LABEL_CHARS: usize = 100;
const MAX_BUTTONS: usize = 5;
/// Discord allows 2000; longer texts are attached as a file as well.
const MAX_TEXT_CHARS: usize = 1900;

pub fn shorten(text: &str) -> String {
    text.chars().take(MAX_LABEL_CHARS).collect()
}

/// A message under construction.
#[derive(Default)]
pub struct View {
    pub text: String,
    /// Shown between the text and the buttons.
    pub picture: Option<Picture>,
    pub rows: Vec<Component>,
}

pub struct Picture {
    pub jpeg: Vec<u8>,
    /// Read aloud by screen readers.
    pub description: String,
}

impl View {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    pub fn picture(mut self, jpeg: Vec<u8>, description: &str) -> Self {
        let description = description.to_owned();
        self.picture = Some(Picture { jpeg, description });
        self
    }

    pub fn row(mut self, component: impl Into<Component>) -> Self {
        self.rows.push(action_row(vec![component.into()]));
        self
    }

    /// Buttons side by side, in as many rows as needed.
    pub fn buttons(mut self, buttons: Vec<Component>) -> Self {
        for chunk in buttons.chunks(MAX_BUTTONS) {
            self.rows.push(action_row(chunk.to_vec()));
        }
        self
    }

    /// Text for a public post, which has no attached file.
    pub fn post_text(&self) -> String {
        fit(self.text.clone()).0
    }

    /// Private answer. NOTE: No mentions are allowed, so texts written by
    /// users can never ping anyone.
    pub fn into_data(self) -> InteractionResponseData {
        let (content, mut files) = fit(self.text);
        if let Some(picture) = self.picture {
            let mut file = Attachment::from_bytes("map.jpg".into(), picture.jpeg, 1);
            file.description(picture.description);
            files.push(file);
        }
        InteractionResponseData {
            allowed_mentions: Some(AllowedMentions::default()),
            // NOTE: Even an empty list makes the request larger and slower.
            attachments: (!files.is_empty()).then_some(files),
            components: Some(self.rows),
            content: Some(content),
            flags: Some(MessageFlags::EPHEMERAL),
            ..Default::default()
        }
    }
}

/// Shorten long texts and attach the complete one as a file.
fn fit(text: String) -> (String, Vec<Attachment>) {
    if text.chars().count() <= MAX_TEXT_CHARS {
        return (text, Vec::new());
    }
    let start: String = text.chars().take(MAX_TEXT_CHARS).collect();
    let file = Attachment::from_bytes("details.txt".into(), text.into_bytes(), 0);
    (format!("{start} …"), vec![file])
}

fn action_row(components: Vec<Component>) -> Component {
    ActionRow {
        id: None,
        components,
    }
    .into()
}

pub fn button(id: impl Into<String>, label: &str, style: ButtonStyle) -> Component {
    Button {
        id: None,
        custom_id: Some(id.into()),
        disabled: false,
        emoji: None,
        label: Some(label.into()),
        sku_id: None,
        style,
        url: None,
    }
    .into()
}

pub fn option(label: &str, description: &str, value: impl Into<String>) -> SelectMenuOption {
    SelectMenuOption {
        default: false,
        description: (!description.is_empty()).then(|| shorten(description)),
        emoji: None,
        label: shorten(label),
        value: value.into(),
    }
}

fn empty_menu(id: &str, placeholder: &str, kind: SelectMenuType) -> SelectMenu {
    SelectMenu {
        id: None,
        channel_types: None,
        custom_id: id.into(),
        default_values: None,
        disabled: false,
        kind,
        max_values: None,
        min_values: None,
        options: None,
        placeholder: Some(placeholder.into()),
        required: None,
    }
}

/// Menu for one choice. NOTE: Discord rejects menus without options.
pub fn menu(id: &str, placeholder: &str, options: Vec<SelectMenuOption>) -> SelectMenu {
    SelectMenu {
        options: Some(options),
        ..empty_menu(id, placeholder, SelectMenuType::Text)
    }
}

/// Menu for any number of choices up to `max`, also none.
pub fn multi_menu(
    id: &str,
    placeholder: &str,
    options: Vec<SelectMenuOption>,
    max: usize,
) -> SelectMenu {
    let max = max.min(options.len()).min(MAX_ENTRIES);
    SelectMenu {
        min_values: Some(0),
        max_values: u8::try_from(max).ok(),
        ..menu(id, placeholder, options)
    }
}

/// Menu with the roles, channels or people of the server; can be left empty.
pub fn server_menu(
    id: &str,
    placeholder: &str,
    kind: SelectMenuType,
    current: Option<SelectDefaultValue>,
) -> SelectMenu {
    SelectMenu {
        default_values: current.map(|value| vec![value]),
        min_values: Some(0),
        max_values: Some(1),
        ..empty_menu(id, placeholder, kind)
    }
}

/// A form in a pop-up window. Discord allows at most five fields.
pub struct Form {
    pub id: String,
    pub title: String,
    pub fields: Vec<Component>,
}

/// NOTE: Discord allows 45 characters for `label` and 100 for `hint`.
pub fn field(label: &str, hint: &str, component: impl Into<Component>) -> Component {
    let label = LabelBuilder::new(label, component.into());
    if hint.is_empty() {
        label.build().into()
    } else {
        label.description(hint).build().into()
    }
}

/// One line of text.
pub fn line(id: &str, value: impl Into<String>, required: bool, max: u16) -> TextInput {
    let value = value.into();
    // Discord replaced the label of the input by the surrounding `field`.
    #[allow(deprecated)]
    TextInput {
        custom_id: id.into(),
        id: None,
        label: None,
        max_length: Some(max),
        min_length: None,
        placeholder: None,
        required: Some(required),
        style: TextInputStyle::Short,
        value: (!value.is_empty()).then_some(value),
    }
}

/// Several lines of text.
pub fn paragraph(id: &str, value: impl Into<String>, required: bool, max: u16) -> TextInput {
    TextInput {
        style: TextInputStyle::Paragraph,
        ..line(id, value, required, max)
    }
}

/// Plain text inside a form.
pub fn note(text: impl Into<String>) -> Component {
    TextDisplay {
        content: text.into(),
        id: None,
    }
    .into()
}

/// What a click, menu choice or submitted form contains.
#[derive(Default)]
pub struct Input {
    /// Choices of a menu.
    pub values: Vec<String>,
    fields: HashMap<String, Vec<String>>,
    pub file: Option<UploadedFile>,
}

/// A file that belongs to a form.
#[derive(Clone, Debug, PartialEq)]
pub enum UploadedFile {
    /// Address at Discord.
    Discord(String),
    /// Content, received by the website.
    Content(Vec<u8>),
}

impl Input {
    /// What the website sends instead of an interaction.
    pub fn new(
        values: Vec<String>,
        fields: HashMap<String, Vec<String>>,
        file: Option<UploadedFile>,
    ) -> Self {
        Self {
            values,
            fields,
            file,
        }
    }

    /// Take everything of interest out of a button, menu or form.
    pub fn from_data(data: InteractionData) -> Option<(String, Self)> {
        match data {
            InteractionData::MessageComponent(data) => {
                let input = Self {
                    values: data.values,
                    ..Self::default()
                };
                Some((data.custom_id, input))
            }
            InteractionData::ModalSubmit(data) => Some(Self::from_form(*data)),
            _ => None,
        }
    }

    fn from_form(data: ModalInteractionData) -> (String, Self) {
        fn texts<T: ToString>(values: &[T]) -> Vec<String> {
            values.iter().map(ToString::to_string).collect()
        }
        let mut input = Self::default();
        for component in data.components {
            let ModalInteractionComponent::Label(label) = component else {
                continue;
            };
            let (id, values) = match *label.component {
                ModalInteractionComponent::TextInput(c) => (c.custom_id, vec![c.value]),
                ModalInteractionComponent::StringSelect(c) => (c.custom_id, c.values),
                ModalInteractionComponent::UserSelect(c) => (c.custom_id, texts(&c.values)),
                ModalInteractionComponent::ChannelSelect(c) => (c.custom_id, texts(&c.values)),
                ModalInteractionComponent::FileUpload(c) => {
                    let files = data.resolved.as_ref().map(|r| &r.attachments);
                    let file = c.values.first().and_then(|id| files?.get(id));
                    input.file = file.map(|f| UploadedFile::Discord(f.url.clone()));
                    continue;
                }
                _ => continue,
            };
            input.fields.insert(id, values);
        }
        (data.custom_id, input)
    }

    /// Everything a form contains, for modules that define their own fields.
    pub fn fields(&self) -> &HashMap<String, Vec<String>> {
        &self.fields
    }

    /// All choices of a menu inside a form.
    pub fn choices(&self, field: &str) -> &[String] {
        self.fields.get(field).map_or(&[], Vec::as_slice)
    }

    /// Trimmed text or first choice; empty if missing.
    pub fn text(&self, field: &str) -> &str {
        self.choices(field).first().map_or("", |text| text.trim())
    }

    pub fn number<T: std::str::FromStr>(&self, field: &str) -> Result<T> {
        parse_number(self.text(field))
    }
}

pub fn parse_number<T: std::str::FromStr>(text: &str) -> Result<T> {
    text.trim().parse().map_err(|_| {
        refusal(
            format!("„{}“ ist keine gültige Zahl.", shorten(text)),
            format!("\"{}\" is not a valid number.", shorten(text)),
        )
    })
}

/// `3-5` or `4`, which means `4-4`.
pub fn parse_range<T: std::str::FromStr + Copy>(text: &str) -> Result<(T, T)> {
    // Phones like to replace the hyphen by a dash.
    match text.split_once(['-', '–']) {
        Some((from, to)) => Ok((parse_number(from)?, parse_number(to)?)),
        None => parse_number(text).map(|n| (n, n)),
    }
}

/// Hours like `3`, `3.5` or `3,5` as minutes.
pub fn parse_hours(text: &str) -> Result<u32> {
    let hours: f64 = parse_number(&text.replace(',', "."))?;
    // Out of range values become 0 or the maximum, which the core refuses.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok((hours * 60.0).round() as u32)
}

pub fn format_hours(minutes: u32, lang: Language) -> String {
    let hours = format!("{:.2}", f64::from(minutes) / 60.0);
    let hours = hours.trim_end_matches('0').trim_end_matches('.');
    if lang == Language::De {
        hours.replace('.', ",")
    } else {
        hours.to_owned()
    }
}

/// Where to get the data of a character from D&D Beyond.
#[derive(Debug, PartialEq)]
pub enum Source {
    Link(u64),
    File(UploadedFile),
}

impl Source {
    /// A file wins, because uploading one is the more deliberate action.
    pub fn from_input(input: &Input) -> Result<Self> {
        match &input.file {
            Some(file) => Ok(Self::File(file.clone())),
            None => character_id(input.text("link")).map(Self::Link),
        }
    }
}

/// What happens with the character data after loading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Purpose {
    Create,
    Edit(u64),
    LevelUp(u64),
    /// Compare with what was submitted, then approve.
    Approve {
        id: u64,
        revision: u32,
    },
}

/// Reaction to a request.
pub enum Reply {
    /// Show a page. Replaces the previous private page, if there is one.
    Show(View),
    /// Short message in addition to the current page.
    Say(String),
    Ask(Form),
    /// Takes longer: Discord is told to wait, then the page follows.
    Work(Work),
}

/// What to do while Discord waits.
pub enum Work {
    /// Load a character from D&D Beyond or an uploaded file.
    Character(Source, Purpose),
    /// Prepare the image of a map.
    Map(MapFile, NewMap),
    /// Load something for the module with this ID.
    Module(String, Load),
    Ai(Task),
    /// Save the community data now.
    Backup,
}

pub enum MapFile {
    /// Name of a file in the import folder.
    Folder(String),
    Upload(UploadedFile),
}

pub struct NewMap {
    pub target: MapTarget,
    pub title: String,
    pub dm_only: bool,
}

/// Everything a page needs to know about a request.
pub struct Context<'a> {
    pub guild: &'a Guild,
    pub settings: Arc<Settings>,
    pub actor: Actor,
    /// IDs of the inbox messages that the answer contains.
    pub shown_messages: RefCell<Vec<u64>>,
}

impl<'a> Context<'a> {
    pub fn new(guild: &'a Guild, settings: Arc<Settings>, actor: Actor) -> Self {
        Self {
            guild,
            settings,
            actor,
            shown_messages: RefCell::default(),
        }
    }

    pub fn lang(&self) -> Language {
        self.settings.language
    }

    pub fn t<'t>(&self, de: &'t str, en: &'t str) -> &'t str {
        self.lang().text(de, en)
    }

    pub fn may(&self, right: Right) -> bool {
        self.actor.may(&self.settings, right)
    }

    /// NOTE: Keeps useless pages away. The core checks every change again.
    pub fn require(&self, right: Right) -> Result<()> {
        require_right(&self.actor, &self.settings, right)
    }

    /// Entries of one page, and buttons for the pages before and after it.
    /// `id` receives the page number and returns the button ID.
    pub fn page<'t, T>(
        &self,
        items: &'t [T],
        page: usize,
        id: impl Fn(usize) -> String,
    ) -> (&'t [T], Vec<Component>) {
        let last = items.len().saturating_sub(1) / MAX_ENTRIES;
        let page = page.min(last);
        let start = page * MAX_ENTRIES;
        let end = items.len().min(start + MAX_ENTRIES);
        let mut buttons = Vec::new();
        if page > 0 {
            buttons.push(button(id(page - 1), "◀", ButtonStyle::Secondary));
        }
        if page < last {
            buttons.push(button(id(page + 1), "▶", ButtonStyle::Secondary));
        }
        (&items[start..end], buttons)
    }
}

/// The person behind an interaction, as confirmed by Discord.
pub fn actor(interaction: &Interaction) -> Actor {
    let member = interaction.member.as_ref();
    Actor {
        user: interaction.author_id().map_or(0, |id| id.get()),
        admin: member
            .and_then(|m| m.permissions)
            .is_some_and(|p| p.contains(Permissions::ADMINISTRATOR)),
        roles: member.map_or(vec![], |m| m.roles.iter().map(|r| r.get()).collect()),
    }
}

/// Whether the interaction comes from a private page that can be replaced.
fn on_private_page(interaction: &Interaction) -> bool {
    interaction
        .message
        .as_ref()
        .and_then(|m| m.flags)
        .is_some_and(|f| f.contains(MessageFlags::EPHEMERAL))
}

/// Kind of response for showing a page, now or after loading.
pub fn page_kind(interaction: &Interaction, later: bool) -> InteractionResponseType {
    use InteractionResponseType as Kind;
    match (on_private_page(interaction), later) {
        (true, false) => Kind::UpdateMessage,
        (true, true) => Kind::DeferredUpdateMessage,
        (false, false) => Kind::ChannelMessageWithSource,
        (false, true) => Kind::DeferredChannelMessageWithSource,
    }
}

pub fn private_message(view: View) -> InteractionResponse {
    InteractionResponse {
        kind: InteractionResponseType::ChannelMessageWithSource,
        data: Some(view.into_data()),
    }
}

pub fn form(form: Form) -> InteractionResponse {
    InteractionResponse {
        kind: InteractionResponseType::Modal,
        data: Some(InteractionResponseData {
            components: Some(form.fields),
            custom_id: Some(form.id),
            title: Some(form.title),
            ..Default::default()
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_values_are_understood() {
        assert_eq!(parse_range::<u8>("3 – 5").unwrap(), (3, 5));
        assert_eq!(parse_range::<u8>("4").unwrap(), (4, 4));
        assert!(parse_range::<u8>("4-").is_err());
        assert_eq!(parse_hours("3,5").unwrap(), 210);
        assert!(parse_hours("lang").is_err());
        assert_eq!(parse_hours("-1").unwrap(), 0);
        assert_eq!(format_hours(210, Language::De), "3,5");
        assert_eq!(format_hours(600, Language::En), "10");
    }

    #[test]
    fn long_texts_are_attached_completely() {
        let (text, files) = fit("ä".repeat(3000));
        assert!(text.chars().count() < 2000);
        assert_eq!(files[0].file.len(), 6000);
        assert!(fit("kurz".into()).1.is_empty());
    }
}
