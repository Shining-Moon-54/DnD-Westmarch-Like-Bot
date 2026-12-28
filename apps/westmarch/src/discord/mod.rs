//! Discord adapter: connection, command registration and message dispatch.
//! What the bot answers is decided in `panel`; module state lives in the core.
mod admin;
mod ai;
mod auctions;
mod backups;
mod beyond;
mod boundaries;
mod campaigns;
mod characters;
mod crafting;
mod delivery;
mod economy;
pub mod maps;
mod members;
mod module_work;
mod panel;
mod programs;
mod quests;
mod rules;
mod shop;
#[cfg(test)]
mod tests;
mod trade;
pub mod ui;
mod updates;
mod website;

use anyhow::{anyhow, bail, Result};
pub use members::{Person, Place};
use panel::Answer;
pub use panel::Panel;
use std::{future::Future, sync::Arc, time::Duration};
use tokio::{sync::Notify, task::JoinSet};
use twilight_gateway::{
    CloseFrame, ConfigBuilder, Event, EventTypeFlags, Intents, Shard, ShardId, StreamExt as _,
};
use twilight_http::{error::ErrorType, Client};
use twilight_model::{
    application::interaction::Interaction,
    http::interaction::InteractionResponse,
    id::{
        marker::{ApplicationMarker, GuildMarker, InteractionMarker},
        Id,
    },
};
use ui::{View, Work};
use westmarch_core::guild::Actor;

/// How long a stopping bot may finish running answers and say goodbye.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// Check token and server access. Returns the server name.
pub async fn verify(token: &str, guild: u64) -> Result<String> {
    let guild = Id::new_checked(guild).ok_or_else(|| anyhow!("Invalid server ID"))?;
    let (_, name) = verify_with(&Client::new(token.to_owned()), guild).await?;
    Ok(name)
}

/// NOTE: Library errors are replaced by our own texts on purpose. They could
/// contain request details that do not belong in logs.
async fn verify_with(
    client: &Client,
    guild: Id<GuildMarker>,
) -> Result<(Id<ApplicationMarker>, String)> {
    let unreadable = |_| anyhow!("Unexpected answer from Discord");

    let user = client.current_user().await.map_err(|e| {
        if is_unauthorized(e.kind()) {
            anyhow!("Discord rejected the bot token")
        } else {
            anyhow!("Discord is not reachable; check the network and try again")
        }
    })?;
    if !user.model().await.map_err(unreadable)?.bot {
        bail!("Use an application bot token, not a user token");
    }

    let application = client
        .current_user_application()
        .await
        .map_err(|_| anyhow!("Cannot look up Discord application"))?
        .model()
        .await
        .map_err(unreadable)?
        .id;
    // 3072: View Channel and Send Messages, needed for quest and rule posts.
    let server = client.guild(guild).await.map_err(|_| anyhow!(
        "Cannot access the configured server. Invite the bot with an authorized account: https://discord.com/oauth2/authorize?client_id={application}&scope=bot%20applications.commands&permissions=3072&guild_id={guild}"
    ))?;
    Ok((application, server.model().await.map_err(unreadable)?.name))
}

fn is_unauthorized(kind: &ErrorType) -> bool {
    match kind {
        ErrorType::Unauthorized => true,
        ErrorType::Response { status, .. } => status.get() == 401,
        _ => false,
    }
}

/// Connect to Discord and answer until the program is stopped.
pub async fn run(token: &str, guild: u64, panel: Panel) -> Result<()> {
    let guild = Id::new_checked(guild).ok_or_else(|| anyhow!("Invalid server ID"))?;
    let client = Client::new(token.to_owned());
    let (application, _) = verify_with(&client, guild).await?;
    // Load the modules now, so that the first answer is already fast. Blocking
    // is fine here, nothing else is running yet. Errors are shown on use.
    if let Ok(modules) = panel.modules.snapshot() {
        panel.programs.prepare(&modules);
    }
    // NOTE: Slash commands and buttons arrive without any intent. Requesting
    // none keeps server, member and message data out of the bot entirely.
    let config = ConfigBuilder::new(token.to_owned(), Intents::empty()).build();
    let bot = Bot {
        client,
        application,
        guild,
        panel,
        changed: Notify::new(),
        members: members::Members::default(),
    };
    let bot = Arc::new(bot);
    let website = tokio::spawn(crate::web::run(Arc::clone(&bot)));
    let result = serve(
        bot,
        Shard::with_config(ShardId::ONE, config),
        crate::shutdown_signal(),
    )
    .await;
    website.abort();
    result
}

pub struct Bot {
    client: Client,
    application: Id<ApplicationMarker>,
    guild: Id<GuildMarker>,
    pub panel: Panel,
    /// Set after requests that may have queued messages or posts.
    pub changed: Notify,
    members: members::Members,
}

/// Event loop. The gateway library reconnects by itself; the stream ends only
/// after an error that a reconnect cannot fix.
async fn serve(bot: Arc<Bot>, mut shard: Shard, stop: impl Future<Output = ()>) -> Result<()> {
    let events = EventTypeFlags::READY | EventTypeFlags::INTERACTION_CREATE;
    let mut answers = JoinSet::new();
    let delivery = tokio::spawn(delivery::run(Arc::clone(&bot)));
    let timers = tokio::spawn(module_work::run(Arc::clone(&bot)));
    let backups = tokio::spawn(backups::run(Arc::clone(&bot)));
    let updates = tokio::spawn(updates::run(Arc::clone(&bot)));
    let mut registered = false;
    let mut stopping = false;
    tokio::pin!(stop);

    loop {
        let event = tokio::select! {
            () = &mut stop => {
                stopping = true;
                break;
            }
            event = shard.next_event(events) => event,
        };
        match event {
            Some(Ok(Event::Ready(ready))) => {
                println!("Discord connected as {}.", ready.user.name);
                // Try again on the next connection if this fails.
                if !registered {
                    registered = bot.register_commands().await;
                }
            }
            // Each answer runs on its own, so a slow one delays nobody else.
            Some(Ok(Event::InteractionCreate(interaction))) => {
                let bot = Arc::clone(&bot);
                answers.spawn(async move { bot.answer(interaction.0).await });
            }
            Some(Ok(_)) => {}
            Some(Err(_)) => eprintln!("Discord gateway problem; reconnecting if possible."),
            None => break,
        }
        // Forget finished answers, otherwise the set grows forever.
        while answers.try_join_next().is_some() {}
    }

    // Undelivered tasks are saved and continue with the next start.
    delivery.abort();
    timers.abort();
    backups.abort();
    updates.abort();
    let finish = async {
        if stopping {
            shard.close(CloseFrame::NORMAL);
            // NOTE: Stop at Discord's confirmation. Reading any further would
            // make the library connect again.
            while let Some(Ok(event)) = shard.next_event(EventTypeFlags::empty()).await {
                if matches!(event, Event::GatewayClose(_)) {
                    break;
                }
            }
        }
        while answers.join_next().await.is_some() {}
    };
    let _ = tokio::time::timeout(SHUTDOWN_TIMEOUT, finish).await;
    if !stopping {
        bail!("Discord closed the connection permanently; check the bot token");
    }
    Ok(())
}

impl Bot {
    /// Register the commands for the configured server only.
    async fn register_commands(&self) -> bool {
        let result = self
            .client
            .interaction(self.application)
            .set_guild_commands(self.guild, &panel::commands())
            .await;
        match result {
            Ok(_) => println!("Guild commands registered for {}.", self.guild),
            Err(_) => eprintln!(
                "Could not register guild commands; check application install and permissions."
            ),
        }
        result.is_ok()
    }

    /// Answer from memory if possible. Everything that may wait for the disk or
    /// a lock goes to a separate thread.
    async fn respond(self: &Arc<Self>, interaction: Interaction) -> Option<Answer> {
        if !self.panel.uses_disk(&interaction) {
            if let Some(modules) = self.panel.modules.cached() {
                return self.panel.respond(interaction, &Ok(modules));
            }
        }
        let bot = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let modules = bot.panel.modules.snapshot();
            bot.panel.respond(interaction, &modules)
        })
        .await
        .ok()?
    }

    /// NOTE: Discord waits only three seconds for an answer.
    async fn answer(self: Arc<Self>, interaction: Interaction) {
        if interaction.guild_id != Some(self.guild) {
            return;
        }
        let (id, token) = (interaction.id, interaction.token.clone());
        let user = ui::actor(&interaction).user;
        let changes = self.panel.uses_disk(&interaction);
        let answered = match self.respond(interaction).await {
            None => return,
            Some(Answer::Now {
                response,
                shown_messages,
            }) => {
                let sent = self.send(id, &token, &response).await;
                if sent && !shown_messages.is_empty() {
                    self.clear_inbox(user, shown_messages).await;
                }
                sent
            }
            Some(Answer::Later { wait, work, actor }) => {
                self.send(id, &token, &wait).await
                    && match self.work(work, actor).await {
                        Some(view) => self.replace(&token, view).await,
                        None => false,
                    }
            }
        };
        if !answered {
            eprintln!("Discord interaction response failed.");
        }
        if changes {
            self.changed.notify_one();
        }
    }

    /// Work that takes longer than Discord waits for a first answer.
    pub async fn work(self: &Arc<Self>, work: Work, actor: Actor) -> Option<View> {
        let bot = Arc::clone(self);
        let finished = match work {
            Work::Character(source, purpose) => {
                let sheet = beyond::load(source).await;
                tokio::task::spawn_blocking(move || bot.panel.loaded(actor, purpose, sheet)).await
            }
            Work::Module(module, load) => {
                let answer = self.load_for_module(&actor, &module, load, false).await;
                let show = move || bot.panel.module_answered(actor, &module, answer);
                tokio::task::spawn_blocking(show).await
            }
            Work::Ai(task) => return self.work_with_ai(task, actor).await.ok(),
            Work::Backup => tokio::task::spawn_blocking(move || bot.panel.back_up(actor)).await,
            Work::Map(file, new) => {
                let source = maps::load(file).await;
                tokio::task::spawn_blocking(move || bot.panel.add_map(actor, &new, source)).await
            }
        };
        finished.ok()
    }

    async fn clear_inbox(self: &Arc<Self>, user: u64, seen: Vec<u64>) {
        let bot = Arc::clone(self);
        let clear = move || bot.panel.community.clear_inbox(user, &seen);
        if !matches!(tokio::task::spawn_blocking(clear).await, Ok(Ok(()))) {
            eprintln!("Community data problem: a message will be shown again.");
        }
    }

    async fn send(
        &self,
        id: Id<InteractionMarker>,
        token: &str,
        response: &InteractionResponse,
    ) -> bool {
        let interaction = self.client.interaction(self.application);
        interaction
            .create_response(id, token, response)
            .await
            .is_ok()
    }

    /// Fill in the page after Discord was asked to wait.
    async fn replace(&self, token: &str, view: View) -> bool {
        let data = view.into_data();
        self.client
            .interaction(self.application)
            .update_response(token)
            .content(data.content.as_deref())
            .components(data.components.as_deref())
            .attachments(data.attachments.as_deref().unwrap_or_default())
            // Removes the file of the previous page.
            .keep_attachment_ids(&[])
            .allowed_mentions(data.allowed_mentions.as_ref())
            .await
            .is_ok()
    }
}
