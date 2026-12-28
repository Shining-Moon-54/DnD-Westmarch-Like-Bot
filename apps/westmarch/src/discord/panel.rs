//! Entry point for all requests: commands, main menu and module pages. Other
//! pages are in the file of their topic.
//! Request-to-response logic without network access. The current modules are
//! passed in, so opening them never touches the disk.
use super::{
    admin, ai, auctions, backups, boundaries, campaigns, characters, crafting, economy, maps,
    programs, quests, rules, shop, trade,
    ui::{
        self, button, menu, option, page_kind, shorten, Context, Input, NewMap, Purpose, Reply,
        View, Work, MAX_ENTRIES,
    },
    updates, website,
};
use crate::{ai::Provider, web::Logins};
use anyhow::Result;
use std::sync::Arc;
use twilight_model::{
    application::{
        command::{Command, CommandOptionChoice, CommandOptionChoiceValue, CommandType},
        interaction::{
            application_command::{CommandData, CommandOptionValue},
            message_component::MessageComponentInteractionData,
            Interaction, InteractionData, InteractionType,
        },
    },
    channel::message::{
        component::{ButtonStyle, Component, SelectMenuOption},
        MessageFlags,
    },
    http::interaction::{InteractionResponse, InteractionResponseData, InteractionResponseType},
};
use twilight_util::builder::command::{CommandBuilder, StringBuilder};
use westmarch_core::{
    backups::Backups,
    characters::Sheet,
    config::Language,
    guild::{Actor, Guild, Refusal},
    maps::MapSource,
    modules::{Installed, Kind, ModuleState, ModuleStore, Registry},
    programs::Programs,
    settings::{Feature, Right},
    ORIGINAL, VERSION,
};

// NOTE: These IDs are stored in messages already sent. Renaming one breaks the
// buttons of older messages.
const LIST_BUTTON: &str = "westmarch:modules";
const OPEN_MENU: &str = "westmarch:open";
/// All other pages: `wm:<area>:<action>:<number>`, sometimes with more text.
const PAGE_PREFIX: &str = "wm:";

/// Leaves room for the footer below Discord's limit of 2000 characters.
const MAX_LIST_CHARS: usize = 1500;

/// Module data for one answer, or the reason why it is unavailable.
pub type Modules = Result<Arc<Registry>>;

pub struct Panel {
    pub lang: Language,
    pub modules: ModuleStore,
    pub community: Arc<Guild>,
    pub programs: Programs,
    pub logins: Logins,
    /// `None` until the operator has chosen a provider.
    pub ai: Option<Provider>,
    pub plans: ai::Plans,
    pub backups: Backups,
    pub new_version: updates::NewVersion,
}

/// How to answer a request.
pub enum Answer {
    /// The messages are deleted once Discord has accepted the answer.
    Now {
        response: InteractionResponse,
        shown_messages: Vec<u64>,
    },
    /// Send `wait` first, do the work, then show the page that follows.
    Later {
        wait: InteractionResponse,
        work: Work,
        actor: Actor,
    },
}

pub fn commands() -> Vec<Command> {
    let action = StringBuilder::new("action", "Action / Aktion")
        .required(true)
        .choices([
            ("Open / Öffnen", "open"),
            ("List / Liste", "list"),
            ("Enable / Aktivieren (Admin)", "enable"),
            ("Disable / Deaktivieren (Admin)", "disable"),
        ]);
    let id = StringBuilder::new("id", "Module ID / Modul-ID").autocomplete(true);
    vec![
        CommandBuilder::new(
            "westmarch",
            "Westmarch main menu / Hauptmenü",
            CommandType::ChatInput,
        )
        .build(),
        CommandBuilder::new(
            "wm-module",
            "Open or administer modules / Module öffnen oder verwalten",
            CommandType::ChatInput,
        )
        .option(action)
        .option(id)
        .build(),
    ]
}

/// Options of `/wm-module`, also while the user is still typing.
#[derive(Default)]
struct ModuleRequest {
    action: String,
    id: Option<String>,
}

impl From<CommandData> for ModuleRequest {
    fn from(data: CommandData) -> Self {
        let mut request = Self::default();
        for option in data.options {
            let (CommandOptionValue::String(value) | CommandOptionValue::Focused(value, _)) =
                option.value
            else {
                continue;
            };
            match option.name.as_str() {
                "action" => request.action = value,
                "id" => request.id = Some(value),
                _ => {}
            }
        }
        request
    }
}

fn private_message(text: String) -> InteractionResponse {
    ui::private_message(View::new(text))
}

impl Panel {
    /// Whether answering may use the disk. NOTE: Such requests must not be
    /// answered on the event loop; everything else only needs data in memory.
    pub fn uses_disk(&self, interaction: &Interaction) -> bool {
        match &interaction.data {
            Some(InteractionData::ApplicationCommand(data)) if data.name == "westmarch" => {
                self.community.has_inbox(ui::actor(interaction).user)
            }
            Some(InteractionData::ApplicationCommand(data)) => {
                interaction.kind == InteractionType::ApplicationCommand
                    && data.options.iter().any(|option| {
                        matches!(&option.value, CommandOptionValue::String(v) if v == "enable" || v == "disable" || v == "open")
                    })
            }
            Some(InteractionData::MessageComponent(data)) => {
                data.custom_id != LIST_BUTTON
            }
            _ => true,
        }
    }

    /// Answer one interaction. `None` means it is not meant for this bot.
    pub fn respond(&self, interaction: Interaction, modules: &Modules) -> Option<Answer> {
        let cx = Context::new(
            &self.community,
            self.community.settings(),
            ui::actor(&interaction),
        );
        let (now, later) = (
            page_kind(&interaction, false),
            page_kind(&interaction, true),
        );
        let has_file = interaction
            .message
            .as_ref()
            .is_some_and(|m| !m.attachments.is_empty());
        let response = match (interaction.kind, interaction.data?) {
            (InteractionType::ApplicationCommand, InteractionData::ApplicationCommand(data)) => {
                match data.name.as_str() {
                    "westmarch" => ui::private_message(self.home(&cx).ok()?),
                    "wm-module" => self.module_action(&cx, (*data).into(), modules),
                    _ => return None,
                }
            }
            (
                InteractionType::ApplicationCommandAutocomplete,
                InteractionData::ApplicationCommand(data),
            ) if data.name == "wm-module" => self.suggest(&(*data).into(), cx.actor.admin, modules),
            (InteractionType::MessageComponent, InteractionData::MessageComponent(data))
                if !data.custom_id.starts_with(PAGE_PREFIX) =>
            {
                self.component(&cx, &data, modules)?
            }
            (InteractionType::MessageComponent | InteractionType::ModalSubmit, data) => {
                let (id, input) = Input::from_data(data)?;
                let reply = self.page(&cx, id.strip_prefix(PAGE_PREFIX)?, &input, modules);
                match reply.unwrap_or_else(|error| Reply::Say(self.explain(&error))) {
                    Reply::Show(view) => {
                        let mut data = view.into_data();
                        if has_file {
                            // Removes the file of the previous page.
                            data.attachments.get_or_insert_default();
                        }
                        InteractionResponse {
                            kind: now,
                            data: Some(data),
                        }
                    }
                    Reply::Say(text) => private_message(text),
                    Reply::Ask(form) => ui::form(form),
                    Reply::Work(work) => {
                        let wait = InteractionResponse {
                            kind: later,
                            data: Some(InteractionResponseData {
                                flags: Some(MessageFlags::EPHEMERAL),
                                ..Default::default()
                            }),
                        };
                        return Some(Answer::Later {
                            wait,
                            work,
                            actor: cx.actor,
                        });
                    }
                }
            }
            _ => return None,
        };
        Some(Answer::Now {
            response,
            shown_messages: cx.shown_messages.take(),
        })
    }

    /// Answer a request of the website with the same pages as in Discord.
    ///
    /// NOTE: Discord accepts only buttons and values it has shown before. Here
    /// everything can be made up, so the handlers must check every value.
    pub fn web(&self, actor: Actor, id: &str, input: &Input, modules: &Modules) -> Reply {
        let cx = Context::new(&self.community, self.community.settings(), actor);
        let page = match (id, id.strip_prefix(PAGE_PREFIX)) {
            (LIST_BUTTON, _) => {
                let view = self.list(cx.actor.admin, modules);
                Ok(Reply::Show(
                    view.buttons(vec![characters::home_button(&cx)]),
                ))
            }
            (OPEN_MENU, _) => {
                let module = input.values.first().map_or("", String::as_str);
                self.open(&cx, module, modules).map(Reply::Show)
            }
            // NOTE: Codes for signing in are shown in Discord only. Otherwise
            // a stolen session could be prolonged forever.
            (_, Some(page)) if !page.starts_with("p:") => self.page(&cx, page, input, modules),
            _ => Ok(Reply::Say(characters::unknown(&cx))),
        };
        // NOTE: Unlike Discord, a browser does not confirm that it has received
        // the page, so shown messages count as read right away.
        let shown = cx.shown_messages.take();
        if !shown.is_empty() && self.community.clear_inbox(cx.actor.user, &shown).is_err() {
            eprintln!("Community data problem: a message will be shown again.");
        }
        page.unwrap_or_else(|error| Reply::Say(self.explain(&error)))
    }

    /// Hand over to the file of the area.
    fn page(&self, cx: &Context, id: &str, input: &Input, modules: &Modules) -> Result<Reply> {
        let mut parts = id.splitn(4, ':');
        let area = parts.next().unwrap_or_default();
        let action = parts.next().unwrap_or_default();
        let number = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let rest = parts.next().unwrap_or_default();
        let feature = match area {
            "c" | "m" => Some(Feature::Characters),
            "q" => Some(Feature::Quests),
            "r" => Some(Feature::Rules),
            "e" => Some(Feature::Economy),
            "b" => Some(Feature::Shop),
            "k" => Some(Feature::Campaigns),
            "t" => Some(Feature::Trade),
            "a" => Some(Feature::Auctions),
            "f" => Some(Feature::Crafting),
            "w" => Some(Feature::Maps),
            "i" => Some(Feature::Ai),
            _ => None,
        };
        // Buttons of older messages still work after switching a feature off.
        if feature.is_some_and(|f| !cx.settings.has(f)) {
            let text = cx.t(
                "Diese Funktion ist ausgeschaltet.",
                "This feature is switched off.",
            );
            return Ok(Reply::Say(text.into()));
        }
        match area {
            "home" => self.home(cx).map(Reply::Show),
            "c" => characters::handle(cx, action, number, input),
            "v" => boundaries::owner(cx, action, number, input),
            "m" => characters::moderate(cx, action, number, rest, input),
            "q" => quests::handle(cx, action, number, input),
            "r" => rules::handle(cx, action, number, rest, input),
            "e" => economy::handle(cx, action, number, rest, input),
            "b" => shop::handle(cx, action, number, rest, input),
            "k" => campaigns::handle(cx, action, number, rest, input),
            "t" => trade::handle(cx, action, number, input),
            "a" => auctions::handle(cx, action, number, rest, input),
            "f" => crafting::handle(cx, action, number, rest, input),
            "w" => maps::handle(cx, action, number, rest, input),
            "n" => backups::handle(cx, &self.backups, action),
            "i" => ai::handle(cx, self, action, number, input),
            "s" => admin::handle(cx, action, rest, input),
            "g" => programs::manage(cx, self, action, rest, input, modules),
            // For modules, the "action" is the ID of the module.
            "x" => match self.enabled(action, modules) {
                Some(module) => programs::run(cx, self, module, rest, input),
                None => Ok(Reply::Say(self.not_available())),
            },
            "p" => website::handle(cx, &self.logins, action).map(Reply::Show),
            _ => Ok(Reply::Say(characters::unknown(cx))),
        }
    }

    /// Continue after loading a character from D&D Beyond.
    pub fn loaded(&self, actor: Actor, purpose: Purpose, sheet: Result<Sheet>) -> View {
        self.after_work(actor, |cx| characters::loaded(cx, purpose, sheet))
    }

    /// Prepare a map. Can take minutes for a very large one.
    pub fn add_map(&self, actor: Actor, new: &NewMap, source: Result<MapSource>) -> View {
        self.after_work(actor, |cx| maps::add(cx, new, &source?))
    }

    /// Show what a module says about something it has loaded.
    pub fn module_answered(
        &self,
        actor: Actor,
        module: &str,
        answer: Result<programs::Answer>,
    ) -> View {
        let modules = self.modules.snapshot();
        self.after_work(actor, |cx| match self.enabled(module, &modules) {
            Some(module) => programs::answered(cx, module, answer?),
            None => Ok(View::new(self.not_available()).buttons(vec![characters::home_button(cx)])),
        })
    }

    pub fn after_work(&self, actor: Actor, page: impl FnOnce(&Context) -> Result<View>) -> View {
        let cx = Context::new(&self.community, self.community.settings(), actor);
        page(&cx).unwrap_or_else(|error| {
            View::new(self.explain(&error)).buttons(vec![characters::home_button(&cx)])
        })
    }

    /// NOTE: Only refusals are meant for users. Other errors may contain
    /// internal details.
    pub fn explain(&self, error: &anyhow::Error) -> String {
        if let Some(refusal) = error.downcast_ref::<Refusal>() {
            return self.lang.text(&refusal.de, &refusal.en).to_owned();
        }
        eprintln!("A request failed because of a problem with the community data.");
        self.lang
            .text(
                "Das hat wegen eines technischen Problems nicht funktioniert.",
                "This did not work because of a technical problem.",
            )
            .into()
    }

    fn component(
        &self,
        cx: &Context,
        data: &MessageComponentInteractionData,
        modules: &Modules,
    ) -> Option<InteractionResponse> {
        match data.custom_id.as_str() {
            LIST_BUTTON => Some(ui::private_message(self.list(false, modules))),
            OPEN_MENU => Some(self.open_message(cx, data.values.first()?, modules)),
            _ => None,
        }
    }

    /// Main menu, with messages that could not be delivered privately.
    fn home(&self, cx: &Context) -> Result<View> {
        let intro = cx.t(
            "Willkommen! Was möchtest du tun?",
            "Welcome! What would you like to do?",
        );
        let mut text = format!(
            "**DnD Westmarch Like Bot** · {VERSION}\n{intro}\n\nOriginalprojekt / Original project: {ORIGINAL}"
        );
        for (id, message) in self.community.read_inbox(cx.actor.user)? {
            text.push_str(&format!("\n\n📬 {message}"));
            cx.shown_messages.borrow_mut().push(id);
        }

        if cx.settings.test {
            text.push_str(cx.t(
                "\n\n🧪 **Testmodus:** Das ist eine Kopie. Nichts davon ändert den echten Server, und private Nachrichten erscheinen nur hier.",
                "\n\n🧪 **Test mode:** This is a copy. Nothing here changes the real server, and private messages appear only here.",
            ));
        }
        if let Some(hint) = updates::hint(cx, self) {
            text.push_str(&format!("\n\n⬆️ {hint}"));
        }

        let mut buttons = Vec::new();
        let mut add = |id: &str, de, en, style| buttons.push(button(id, cx.t(de, en), style));
        let on = |feature| cx.settings.has(feature);
        if on(Feature::Characters) {
            add(
                "wm:c:list:0",
                "Charaktere",
                "Characters",
                ButtonStyle::Primary,
            );
        }
        add(
            "wm:v:boundaries:0",
            "Meine Spielgrenzen",
            "My safety boundaries",
            ButtonStyle::Secondary,
        );
        if on(Feature::Quests) {
            add("wm:q:list:0", "Quests", "Quests", ButtonStyle::Primary);
        }
        if on(Feature::Rules) {
            add("wm:r:list:0", "Regeln", "Rules", ButtonStyle::Primary);
        }
        if on(Feature::Campaigns) {
            let (de, en) = ("Kampagnen", "Campaigns");
            add("wm:k:list:0", de, en, ButtonStyle::Primary);
        }
        if on(Feature::Economy) {
            add("wm:e:account:0", "Konto", "Account", ButtonStyle::Primary);
        }
        if on(Feature::Shop) {
            add("wm:b:list:0", "Shop", "Shop", ButtonStyle::Primary);
        }
        if on(Feature::Trade) {
            add("wm:t:list:0", "Handel", "Trading", ButtonStyle::Primary);
        }
        if on(Feature::Auctions) {
            let (de, en) = ("Auktionshaus", "Auction house");
            add("wm:a:list:0", de, en, ButtonStyle::Primary);
        }
        if on(Feature::Crafting) {
            let (de, en) = ("Herstellung", "Crafting");
            add("wm:f:list:0", de, en, ButtonStyle::Primary);
        }
        if on(Feature::Maps) {
            add("wm:w:list:0", "Karten", "Maps", ButtonStyle::Primary);
        }
        if on(Feature::Ai) {
            add("wm:i:show:0", "KI", "AI", ButtonStyle::Primary);
        }
        add(
            LIST_BUTTON,
            "Aktive Module",
            "Active modules",
            ButtonStyle::Secondary,
        );
        // Accounts are corrected on the page of a character.
        if cx.may(Right::ReviewCharacters) {
            let (de, en) = ("Charaktere prüfen", "Review characters");
            add("wm:m:queue:0", de, en, ButtonStyle::Secondary);
        } else if on(Feature::Economy) && cx.may(Right::CorrectAccounts) {
            let (de, en) = ("Konten korrigieren", "Correct accounts");
            add("wm:m:all:0", de, en, ButtonStyle::Secondary);
        }
        if cx.actor.admin {
            add(
                "wm:s:show:0",
                "Einstellungen",
                "Settings",
                ButtonStyle::Secondary,
            );
            add(
                "wm:s:rights:0",
                "Rechte verteilen",
                "Hand out rights",
                ButtonStyle::Secondary,
            );
            add(
                "wm:g:list:0",
                "Module verwalten",
                "Manage modules",
                ButtonStyle::Secondary,
            );
            let (de, en) = ("Sicherungen", "Backups");
            add("wm:n:show:0", de, en, ButtonStyle::Secondary);
        }
        // Administrators switch it on there, so they always see it.
        if cx.actor.admin || on(Feature::PlayerWebsite) {
            add("wm:p:show:0", "Webseite", "Website", ButtonStyle::Secondary);
        }
        Ok(View::new(text).buttons(buttons))
    }

    /// Players see enabled modules only, administrators see all of them.
    fn list(&self, admin: bool, modules: &Modules) -> View {
        let Ok(registry) = modules else {
            return View::new(self.unavailable());
        };
        let modules: Vec<&Installed> = registry
            .modules
            .values()
            .filter(|m| admin || m.state() == ModuleState::Enabled)
            .collect();

        let mut text = self.lang.text("**Module**", "**Modules**").to_owned();
        if modules.is_empty() {
            text.push('\n');
            text.push_str(
                self.lang
                    .text("Keine verfügbaren Module.", "No available modules."),
            );
        }
        let mut length = text.chars().count();
        for module in &modules {
            let package = &module.package;
            let state = self.state_name(module.state());
            let line = format!("\n• `{}` · {} · {state}", package.id, package.version);
            length += line.chars().count();
            if length > MAX_LIST_CHARS {
                text.push_str(self.lang.text(
                    "\n… weitere Module über die lokale CLI.",
                    "\n… more modules available via local CLI.",
                ));
                break;
            }
            text.push_str(&line);
        }
        text.push_str(&format!("\n\nOriginal: {ORIGINAL}"));
        let menu = self.open_menu(&modules).into_iter();
        menu.fold(View::new(text), View::row)
    }

    /// Menu for opening a module with one click. Discord rejects empty menus.
    fn open_menu(&self, modules: &[&Installed]) -> Option<Component> {
        let options: Vec<SelectMenuOption> = modules
            .iter()
            .filter(|m| m.state() == ModuleState::Enabled)
            .take(MAX_ENTRIES)
            .map(|m| {
                option(
                    m.package.title(self.lang),
                    &m.package.id,
                    m.package.id.clone(),
                )
            })
            .collect();
        let placeholder = self.lang.text("Modul öffnen …", "Open a module …");
        (!options.is_empty()).then(|| menu(OPEN_MENU, placeholder, options).into())
    }

    fn module_action(
        &self,
        cx: &Context,
        request: ModuleRequest,
        modules: &Modules,
    ) -> InteractionResponse {
        let admin = cx.actor.admin;
        if request.action == "list" {
            return ui::private_message(self.list(admin, modules));
        }
        let text = match (request.action.as_str(), request.id) {
            (_, None) => self
                .lang
                .text("Bitte die Modul-ID angeben.", "Specify the module ID.")
                .into(),
            ("open", Some(id)) => return self.open_message(cx, &id, modules),
            // NOTE: Discord hides nothing here, so the permission is checked
            // again for every single change.
            ("enable" | "disable", Some(_)) if !admin => self
                .lang
                .text(
                    "Nur Administratoren dürfen Module ändern.",
                    "Only administrators can change modules.",
                )
                .into(),
            // Shows first what the module wants to do.
            ("enable", Some(id)) if self.is_program(&id, modules) => {
                let page = programs::details(cx, self, &id, modules);
                return ui::private_message(
                    page.unwrap_or_else(|error| View::new(self.explain(&error))),
                );
            }
            ("enable", Some(id)) => self.changed(&self.modules.set_enabled(&id, true)),
            ("disable", Some(id)) => self.changed(&self.modules.set_enabled(&id, false)),
            _ => self
                .lang
                .text("Unbekannte Aktion.", "Unknown action.")
                .into(),
        };
        private_message(text)
    }

    fn open_message(&self, cx: &Context, id: &str, modules: &Modules) -> InteractionResponse {
        let page = self.open(cx, id, modules);
        ui::private_message(page.unwrap_or_else(|error| View::new(self.explain(&error))))
    }

    /// First page of a module.
    fn open(&self, cx: &Context, id: &str, modules: &Modules) -> Result<View> {
        if modules.is_err() {
            return Ok(View::new(self.unavailable()));
        }
        let Some(module) = self.enabled(id, modules) else {
            return Ok(View::new(self.not_available()));
        };
        if module.package.kind == Kind::Program {
            return programs::open(cx, self, module);
        }
        Ok(View::new(format!(
            "**{}**\n{}\n\nOriginal: {ORIGINAL}",
            module.package.title(self.lang),
            module.package.body(self.lang)
        )))
    }

    pub fn enabled<'m>(&self, id: &str, modules: &'m Modules) -> Option<&'m Installed> {
        let module = modules.as_ref().ok()?.modules.get(id)?;
        (module.state() == ModuleState::Enabled).then_some(module)
    }

    fn is_program(&self, id: &str, modules: &Modules) -> bool {
        let module = modules.as_ref().ok().and_then(|r| r.modules.get(id));
        module.is_some_and(|m| m.package.kind == Kind::Program)
    }

    fn not_available(&self) -> String {
        let (de, en) = ("Modul nicht verfügbar.", "Module unavailable.");
        self.lang.text(de, en).into()
    }

    pub fn changed(&self, result: &Result<()>) -> String {
        match result {
            Ok(()) => self
                .lang
                .text("Modulstatus wurde gespeichert.", "Module status saved."),
            Err(_) => self.lang.text(
                "Änderung fehlgeschlagen: Modulstatus und Abhängigkeiten lokal prüfen.",
                "Change failed: check module status and dependencies locally.",
            ),
        }
        .into()
    }

    /// Suggest only modules for which the chosen action makes sense.
    fn suggest(
        &self,
        request: &ModuleRequest,
        admin: bool,
        modules: &Modules,
    ) -> InteractionResponse {
        let wanted = match request.action.as_str() {
            "enable" if admin => Some(ModuleState::Disabled),
            "disable" if admin => Some(ModuleState::Enabled),
            "enable" | "disable" | "list" => None,
            _ => Some(ModuleState::Enabled),
        };
        let typed = request.id.as_deref().unwrap_or_default().to_lowercase();
        let choices = modules
            .iter()
            .flat_map(|registry| registry.modules.values())
            .filter(|m| Some(m.state()) == wanted)
            .filter(|m| {
                let title = m.package.title(self.lang).to_lowercase();
                m.package.id.contains(&typed) || title.contains(&typed)
            })
            .take(MAX_ENTRIES)
            .map(|m| CommandOptionChoice {
                name: shorten(&format!(
                    "{} · {}",
                    m.package.id,
                    m.package.title(self.lang)
                )),
                name_localizations: None,
                value: CommandOptionChoiceValue::String(m.package.id.clone()),
            })
            .collect();
        InteractionResponse {
            kind: InteractionResponseType::ApplicationCommandAutocompleteResult,
            data: Some(InteractionResponseData {
                choices: Some(choices),
                ..Default::default()
            }),
        }
    }

    pub fn state_name(&self, state: ModuleState) -> &'static str {
        match state {
            ModuleState::Enabled => self.lang.text("aktiv", "enabled"),
            ModuleState::Disabled => self.lang.text("deaktiviert", "disabled"),
            ModuleState::Incompatible => self.lang.text("inkompatibel", "incompatible"),
        }
    }

    pub fn unavailable(&self) -> String {
        self.lang
            .text(
                "Modulverwaltung nicht verfügbar. Lokale Diagnose prüfen.",
                "Module registry unavailable. Check local diagnostics.",
            )
            .into()
    }
}
