//! Everything the bot shows: command definitions, texts, buttons and menus.
//! Request-to-response logic without network access. The current modules are
//! passed in, so only enabling and disabling touches the disk.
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
        component::{
            ActionRow, Button, ButtonStyle, Component, SelectMenu, SelectMenuOption, SelectMenuType,
        },
        AllowedMentions, MessageFlags,
    },
    guild::Permissions,
    http::interaction::{InteractionResponse, InteractionResponseData, InteractionResponseType},
};
use twilight_util::builder::command::{CommandBuilder, StringBuilder};
use westmarch_core::{
    config::Language,
    modules::{Installed, ModuleState, ModuleStore, Registry},
    ORIGINAL, VERSION,
};

// NOTE: These IDs are stored in messages already sent. Renaming one breaks the
// buttons of older messages.
const LIST_BUTTON: &str = "westmarch:modules";
const OPEN_MENU: &str = "westmarch:open";

/// Discord limits: entries per menu or suggestion list, characters per label.
const MAX_ENTRIES: usize = 25;
const MAX_LABEL_CHARS: usize = 100;
/// Leaves room for the footer below Discord's limit of 2000 characters.
const MAX_LIST_CHARS: usize = 1500;

/// Module data for one answer, or the reason why it is unavailable.
type Modules = Result<Arc<Registry>>;

pub struct Panel {
    pub lang: Language,
    pub modules: ModuleStore,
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

/// Whether answering may write to the disk. Everything else only reads the
/// module data passed to `respond`.
pub fn may_write(interaction: &Interaction) -> bool {
    let Some(InteractionData::ApplicationCommand(data)) = &interaction.data else {
        return false;
    };
    interaction.kind == InteractionType::ApplicationCommand
        && data.options.iter().any(|option| {
            matches!(&option.value, CommandOptionValue::String(v) if v == "enable" || v == "disable")
        })
}

fn is_admin(interaction: &Interaction) -> bool {
    interaction
        .member
        .as_ref()
        .and_then(|member| member.permissions)
        .is_some_and(|p| p.contains(Permissions::ADMINISTRATOR))
}

/// Message visible only to the person who asked. Module texts can never ping
/// anyone, because no mentions are allowed.
fn private_message(content: String, components: Vec<Component>) -> InteractionResponse {
    let rows = components
        .into_iter()
        .map(|component| {
            Component::ActionRow(ActionRow {
                id: None,
                components: vec![component],
            })
        })
        .collect();
    InteractionResponse {
        kind: InteractionResponseType::ChannelMessageWithSource,
        data: Some(InteractionResponseData {
            allowed_mentions: Some(AllowedMentions::default()),
            components: Some(rows),
            content: Some(content),
            flags: Some(MessageFlags::EPHEMERAL),
            ..Default::default()
        }),
    }
}

fn shorten(text: &str) -> String {
    text.chars().take(MAX_LABEL_CHARS).collect()
}

impl Panel {
    /// Answer one interaction. `None` means it is not meant for this bot.
    pub fn respond(
        &self,
        interaction: Interaction,
        modules: &Modules,
    ) -> Option<InteractionResponse> {
        let admin = is_admin(&interaction);
        match (interaction.kind, interaction.data?) {
            (InteractionType::ApplicationCommand, InteractionData::ApplicationCommand(data)) => {
                match data.name.as_str() {
                    "westmarch" => Some(self.home()),
                    "wm-module" => Some(self.module_action((*data).into(), admin, modules)),
                    _ => None,
                }
            }
            (
                InteractionType::ApplicationCommandAutocomplete,
                InteractionData::ApplicationCommand(data),
            ) if data.name == "wm-module" => Some(self.suggest(&(*data).into(), admin, modules)),
            (InteractionType::MessageComponent, InteractionData::MessageComponent(data)) => {
                self.component(&data, modules)
            }
            _ => None,
        }
    }

    fn component(
        &self,
        data: &MessageComponentInteractionData,
        modules: &Modules,
    ) -> Option<InteractionResponse> {
        match data.custom_id.as_str() {
            LIST_BUTTON => Some(self.list(false, modules)),
            OPEN_MENU => Some(private_message(
                self.open(data.values.first()?, modules),
                vec![],
            )),
            _ => None,
        }
    }

    fn home(&self) -> InteractionResponse {
        let intro = self.lang.text(
            "Willkommen! Öffne die Modulübersicht oder verwende /wm-module.",
            "Welcome! Open the module overview or use /wm-module.",
        );
        let button = Component::Button(Button {
            id: None,
            custom_id: Some(LIST_BUTTON.into()),
            disabled: false,
            emoji: None,
            label: Some(self.lang.text("Aktive Module", "Active modules").into()),
            sku_id: None,
            style: ButtonStyle::Primary,
            url: None,
        });
        private_message(
            format!("**DnD Westmarch Like Bot** · {VERSION}\n{intro}\n\nOriginalprojekt / Original project: {ORIGINAL}"),
            vec![button],
        )
    }

    /// Players see enabled modules only, administrators see all of them.
    fn list(&self, admin: bool, modules: &Modules) -> InteractionResponse {
        let Ok(registry) = modules else {
            return private_message(self.unavailable(), vec![]);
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
        private_message(text, self.open_menu(&modules).into_iter().collect())
    }

    /// Menu for opening a module with one click. Discord rejects empty menus.
    fn open_menu(&self, modules: &[&Installed]) -> Option<Component> {
        let options: Vec<SelectMenuOption> = modules
            .iter()
            .filter(|m| m.state() == ModuleState::Enabled)
            .take(MAX_ENTRIES)
            .map(|m| SelectMenuOption {
                default: false,
                description: Some(m.package.id.clone()),
                emoji: None,
                label: shorten(m.package.title(self.lang)),
                value: m.package.id.clone(),
            })
            .collect();
        if options.is_empty() {
            return None;
        }
        Some(Component::SelectMenu(SelectMenu {
            id: None,
            channel_types: None,
            custom_id: OPEN_MENU.into(),
            default_values: None,
            disabled: false,
            kind: SelectMenuType::Text,
            max_values: None,
            min_values: None,
            options: Some(options),
            placeholder: Some(self.lang.text("Modul öffnen …", "Open a module …").into()),
            required: None,
        }))
    }

    fn module_action(
        &self,
        request: ModuleRequest,
        admin: bool,
        modules: &Modules,
    ) -> InteractionResponse {
        if request.action == "list" {
            return self.list(admin, modules);
        }
        let text = match (request.action.as_str(), request.id) {
            (_, None) => self
                .lang
                .text("Bitte die Modul-ID angeben.", "Specify the module ID.")
                .into(),
            ("open", Some(id)) => self.open(&id, modules),
            // NOTE: Discord hides nothing here, so the permission is checked
            // again for every single change.
            ("enable" | "disable", Some(_)) if !admin => self
                .lang
                .text(
                    "Nur Administratoren dürfen Module ändern.",
                    "Only administrators can change modules.",
                )
                .into(),
            ("enable", Some(id)) => self.changed(&self.modules.set_enabled(&id, true)),
            ("disable", Some(id)) => self.changed(&self.modules.set_enabled(&id, false)),
            _ => self
                .lang
                .text("Unbekannte Aktion.", "Unknown action.")
                .into(),
        };
        private_message(text, vec![])
    }

    fn open(&self, id: &str, modules: &Modules) -> String {
        let Ok(registry) = modules else {
            return self.unavailable();
        };
        match registry.modules.get(id) {
            Some(module) if module.state() == ModuleState::Enabled => format!(
                "**{}**\n{}\n\nOriginal: {ORIGINAL}",
                module.package.title(self.lang),
                module.package.body(self.lang)
            ),
            _ => self
                .lang
                .text("Modul nicht verfügbar.", "Module unavailable.")
                .into(),
        }
    }

    fn changed(&self, result: &Result<()>) -> String {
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

    fn state_name(&self, state: ModuleState) -> &'static str {
        match state {
            ModuleState::Enabled => self.lang.text("aktiv", "enabled"),
            ModuleState::Disabled => self.lang.text("deaktiviert", "disabled"),
            ModuleState::Incompatible => self.lang.text("inkompatibel", "incompatible"),
        }
    }

    fn unavailable(&self) -> String {
        self.lang
            .text(
                "Modulverwaltung nicht verfügbar. Lokale Diagnose prüfen.",
                "Module registry unavailable. Check local diagnostics.",
            )
            .into()
    }
}
