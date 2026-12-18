//! Discord is an adapter; persistent module state is owned by westmarch-core.
use anyhow::{anyhow, Result};
use serenity::{
    all::{
        CommandDataOptionValue, CommandInteraction, CommandOptionType, Context, CreateActionRow,
        CreateAllowedMentions, CreateButton, CreateCommand, CreateCommandOption,
        CreateInteractionResponse, CreateInteractionResponseMessage, EventHandler, GatewayIntents,
        GuildId, Http, Interaction, Permissions, Ready,
    },
    async_trait, Client,
};
use std::sync::atomic::{AtomicBool, Ordering};
use westmarch_core::{config::Language, modules::ModuleStore, ORIGINAL, VERSION};

pub async fn verify(token: &str, guild: u64) -> Result<(u64, String)> {
    let http = Http::new(token);
    let user = http
        .get_current_user()
        .await
        .map_err(|_| anyhow!("Discord authentication failed; check the bot token and network"))?;
    if !user.bot {
        return Err(anyhow!("Use an application bot token, not a user token"));
    }
    let app = http
        .get_current_application_info()
        .await
        .map_err(|_| anyhow!("Cannot look up Discord application"))?;
    let guild_id = GuildId::new(guild);
    let target = http.get_guild(guild_id).await.map_err(|_| anyhow!(
        "Cannot access the configured server. Invite the bot with an authorized account: https://discord.com/oauth2/authorize?client_id={}&scope=bot%20applications.commands&permissions=0&guild_id={}", app.id.get(), guild
    ))?;
    Ok((app.id.get(), target.name))
}

struct Handler {
    guild: GuildId,
    lang: Language,
    modules: ModuleStore,
    registered: AtomicBool,
}

fn commands() -> Vec<CreateCommand> {
    vec![
        CreateCommand::new("westmarch").description("Westmarch main menu / Hauptmenü"),
        CreateCommand::new("wm-module")
            .description("Open or administer modules / Module öffnen oder verwalten")
            .add_option(
                CreateCommandOption::new(CommandOptionType::String, "action", "Action / Aktion")
                    .required(true)
                    .add_string_choice("Open / Öffnen", "open")
                    .add_string_choice("List / Liste", "list")
                    .add_string_choice("Enable / Aktivieren (Admin)", "enable")
                    .add_string_choice("Disable / Deaktivieren (Admin)", "disable"),
            )
            .add_option(CreateCommandOption::new(
                CommandOptionType::String,
                "id",
                "Module ID / Modul-ID",
            )),
    ]
}

fn text_option(cmd: &CommandInteraction, name: &str) -> Option<String> {
    cmd.data
        .options
        .iter()
        .find(|o| o.name == name)
        .and_then(|o| {
            if let CommandDataOptionValue::String(value) = &o.value {
                Some(value.clone())
            } else {
                None
            }
        })
}

fn is_admin(cmd: &CommandInteraction) -> bool {
    cmd.member
        .as_ref()
        .and_then(|m| m.permissions)
        .is_some_and(|p| p.contains(Permissions::ADMINISTRATOR))
}

fn safe_message(content: String) -> CreateInteractionResponseMessage {
    CreateInteractionResponseMessage::new()
        .content(content)
        .ephemeral(true)
        .allowed_mentions(CreateAllowedMentions::new())
}

impl Handler {
    fn list(&self, admin: bool) -> String {
        match self.modules.list() {
            Ok(modules) => {
                let mut lines = vec![self.lang.text("**Module**", "**Modules**").to_owned()];
                for m in modules.iter().filter(|m| admin || m.enabled) {
                    let line = format!(
                        "• `{}` · {} · {}",
                        m.package.id,
                        m.package.version,
                        if m.enabled {
                            self.lang.text("aktiv", "enabled")
                        } else {
                            self.lang.text("deaktiviert", "disabled")
                        }
                    );
                    if lines.join("\n").chars().count() + line.chars().count() > 1500 {
                        lines.push(
                            self.lang
                                .text(
                                    "… weitere Module über die lokale CLI.",
                                    "… more modules available via local CLI.",
                                )
                                .to_owned(),
                        );
                        break;
                    }
                    lines.push(line);
                }
                if lines.len() == 1 {
                    lines.push(
                        self.lang
                            .text("Keine verfügbaren Module.", "No available modules.")
                            .into(),
                    );
                }
                lines.push(format!("\nOriginal: {ORIGINAL}"));
                lines.join("\n")
            }
            Err(_) => self
                .lang
                .text(
                    "Modulverwaltung nicht verfügbar. Lokale Diagnose prüfen.",
                    "Module registry unavailable. Check local diagnostics.",
                )
                .into(),
        }
    }

    fn home(&self) -> CreateInteractionResponseMessage {
        let intro = self.lang.text(
            "Willkommen! Öffne die Modulübersicht oder verwende /wm-module.",
            "Welcome! Open the module overview or use /wm-module.",
        );
        safe_message(format!("**DnD Westmarch Like Bot** · {VERSION}\n{intro}\n\nOriginalprojekt / Original project: {ORIGINAL}"))
            .components(vec![CreateActionRow::Buttons(vec![
                CreateButton::new("westmarch:modules").label(self.lang.text("Aktive Module", "Active modules")),
            ])])
    }

    fn module_action(&self, cmd: &CommandInteraction) -> String {
        let action = text_option(cmd, "action").unwrap_or_default();
        let id = text_option(cmd, "id");
        let admin = is_admin(cmd);
        if action == "list" {
            return self.list(admin);
        }
        let Some(id) = id else {
            return self
                .lang
                .text("Bitte die Modul-ID angeben.", "Specify the module ID.")
                .into();
        };
        match action.as_str() {
            "open" => match self.modules.get(&id) {
                Ok(Some(m)) if m.enabled => format!(
                    "**{}**\n{}\n\nOriginal: {ORIGINAL}",
                    m.package.title(self.lang),
                    m.package.body(self.lang)
                ),
                Ok(_) => self
                    .lang
                    .text("Modul nicht verfügbar.", "Module unavailable.")
                    .into(),
                Err(_) => self
                    .lang
                    .text(
                        "Modulverwaltung nicht verfügbar.",
                        "Module registry unavailable.",
                    )
                    .into(),
            },
            "enable" | "disable" => {
                if !admin {
                    return self
                        .lang
                        .text(
                            "Nur Administratoren dürfen Module ändern.",
                            "Only administrators can change modules.",
                        )
                        .into();
                }
                match self.modules.set_enabled(&id, action == "enable") {
                    Ok(()) => self
                        .lang
                        .text("Modulstatus wurde gespeichert.", "Module status saved.")
                        .into(),
                    Err(_) => self
                        .lang
                        .text(
                            "Änderung fehlgeschlagen: Modulstatus und Abhängigkeiten lokal prüfen.",
                            "Change failed: check module status and dependencies locally.",
                        )
                        .into(),
                }
            }
            _ => self
                .lang
                .text("Unbekannte Aktion.", "Unknown action.")
                .into(),
        }
    }
}

#[async_trait]
impl EventHandler for Handler {
    async fn ready(&self, ctx: Context, ready: Ready) {
        if self
            .registered
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            if self
                .guild
                .set_commands(&ctx.http, commands())
                .await
                .is_err()
            {
                eprintln!(
                    "Could not register guild commands; check application install and permissions."
                );
                self.registered.store(false, Ordering::SeqCst);
            } else {
                println!(
                    "Discord connected as {}. Guild commands registered for {}.",
                    ready.user.name,
                    self.guild.get()
                );
            }
        }
    }

    async fn interaction_create(&self, ctx: Context, interaction: Interaction) {
        match interaction {
            Interaction::Command(cmd) => {
                if cmd.guild_id != Some(self.guild) {
                    return;
                }
                let message = match cmd.data.name.as_str() {
                    "westmarch" => self.home(),
                    "wm-module" => safe_message(self.module_action(&cmd)),
                    _ => return,
                };
                if cmd
                    .create_response(&ctx.http, CreateInteractionResponse::Message(message))
                    .await
                    .is_err()
                {
                    eprintln!("Discord interaction response failed.");
                }
            }
            Interaction::Component(component) => {
                if component.guild_id != Some(self.guild)
                    || component.data.custom_id != "westmarch:modules"
                {
                    return;
                }
                if component
                    .create_response(
                        &ctx.http,
                        CreateInteractionResponse::Message(safe_message(self.list(false))),
                    )
                    .await
                    .is_err()
                {
                    eprintln!("Discord component response failed.");
                }
            }
            _ => {}
        }
    }
}

pub async fn run(token: &str, guild: u64, lang: Language, modules: ModuleStore) -> Result<()> {
    verify(token, guild).await?;
    let handler = Handler {
        guild: GuildId::new(guild),
        lang,
        modules,
        registered: AtomicBool::new(false),
    };
    let mut client = Client::builder(token, GatewayIntents::GUILDS)
        .event_handler(handler)
        .await
        .map_err(|_| anyhow!("Cannot initialize Discord client"))?;
    let shutdown = client.shard_manager.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            shutdown.shutdown_all().await;
        }
    });
    client
        .start()
        .await
        .map_err(|_| anyhow!("Discord gateway stopped with an error"))?;
    Ok(())
}
