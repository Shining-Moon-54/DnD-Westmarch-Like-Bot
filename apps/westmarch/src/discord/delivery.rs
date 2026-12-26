//! Sends what the core has queued: private messages, quest posts and rules.
//! Also processes deadlines. Runs next to the event loop.
use super::{quests, rules, ui::View, Bot};
use anyhow::Result;
use std::{collections::HashSet, sync::Arc, time::Duration};
use twilight_http::error::ErrorType;
use twilight_model::{
    channel::message::{AllowedMentions, Component},
    id::Id,
};
use westmarch_core::{
    guild::{now, Pending, Task},
    quests::Post,
};

/// How often deadlines are checked and failed deliveries repeated.
const INTERVAL: Duration = Duration::from_secs(30);

/// Why something was not delivered.
enum Failure {
    /// Network or Discord problem: keep the task and try again.
    Later,
    /// Discord refused; trying again would not help.
    Never,
    /// The post was deleted by someone.
    Gone,
}

impl From<twilight_http::Error> for Failure {
    fn from(error: twilight_http::Error) -> Self {
        match error.kind() {
            ErrorType::Response { status, .. } => match status.get() {
                404 => Self::Gone,
                // 401 means a wrong token, 429 too many requests.
                400..=499 if !matches!(status.get(), 401 | 408 | 429) => Self::Never,
                _ => Self::Later,
            },
            ErrorType::Validation => Self::Never,
            _ => Self::Later,
        }
    }
}

/// Unreadable answers: assume a temporary problem.
impl From<twilight_http::response::DeserializeBodyError> for Failure {
    fn from(_: twilight_http::response::DeserializeBodyError) -> Self {
        Self::Later
    }
}

/// Runs until the bot stops. Tasks not finished by then stay in the database.
pub async fn run(bot: Arc<Bot>) {
    loop {
        if bot.deliver_all().await.is_err() {
            eprintln!("Community data problem; check local diagnostics and free disk space.");
        }
        // Wakes up early after a change, so that messages arrive at once.
        let _ = tokio::time::timeout(INTERVAL, bot.changed.notified()).await;
    }
}

impl Bot {
    async fn deliver_all(self: &Arc<Self>) -> Result<()> {
        let tasks = self
            .blocking(|bot| {
                bot.panel.community.process_due_quests(now())?;
                bot.panel.community.pending_tasks()
            })
            .await?;
        // Several changes of the same post need only one update, the last one.
        let mut newer = HashSet::new();
        let mut superseded = Vec::new();
        for pending in tasks.iter().rev() {
            let post = match pending.task {
                Task::ShowQuest(id) => Some((0, id)),
                Task::ShowRule(id) => Some((1, id)),
                Task::Notify { .. } => None,
            };
            if post.is_some_and(|post| !newer.insert(post)) {
                superseded.push(pending.id);
            }
        }
        for pending in tasks {
            let id = pending.id;
            let result = if superseded.contains(&id) {
                Ok(())
            } else {
                self.deliver(&pending).await
            };
            match result {
                Ok(()) => {}
                // Discord is not reachable, so the other tasks can wait too.
                Err(Failure::Later) => return Ok(()),
                Err(Failure::Never | Failure::Gone) => {
                    if matches!(pending.task, Task::Notify { .. }) {
                        self.blocking(move |bot| bot.panel.community.move_to_inbox(id))
                            .await?;
                        continue;
                    }
                    eprintln!("Discord refused a post; check the channel and the bot permissions.");
                }
            }
            self.blocking(move |bot| bot.panel.community.finish_task(id))
                .await?;
        }
        Ok(())
    }

    /// Run database work without stopping the event loop.
    async fn blocking<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce(&Self) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let bot = Arc::clone(self);
        tokio::task::spawn_blocking(move || work(&bot)).await?
    }

    async fn deliver(self: &Arc<Self>, pending: &Pending) -> Result<(), Failure> {
        match &pending.task {
            Task::Notify { user, text } => self.notify(*user, text).await,
            Task::ShowQuest(id) => self.show_quest(*id).await,
            Task::ShowRule(id) => self.show_rule(*id).await,
        }
    }

    async fn notify(&self, user: u64, text: &str) -> Result<(), Failure> {
        let user = Id::new_checked(user).ok_or(Failure::Never)?;
        let channel = self
            .client
            .create_private_channel(user)
            .await?
            .model()
            .await?;
        self.client
            .create_message(channel.id)
            .content(text)
            .allowed_mentions(Some(&AllowedMentions::default()))
            .await?;
        Ok(())
    }

    async fn show_quest(self: &Arc<Self>, id: u64) -> Result<(), Failure> {
        let loaded = self
            .blocking(move |bot| bot.panel.community.quest_for_post(id))
            .await;
        let quest = loaded.map_err(|_| Failure::Never)?;
        let settings = self.panel.community.settings();
        let view = quests::public_post(&quest, &settings);
        if let Some(post) = quest.post {
            match self.update_post(post, &view).await {
                // Someone deleted the post: create it again.
                Err(Failure::Gone) => {}
                result => return result,
            }
        }
        let Some(channel) = settings.quest_channel.and_then(Id::new_checked) else {
            return Ok(());
        };
        let message = self
            .client
            .create_message(channel)
            .content(&view.post_text())
            .components(&view.rows)
            .allowed_mentions(Some(&AllowedMentions::default()))
            .await?
            .model()
            .await?;
        let post = Post {
            channel: channel.get(),
            message: message.id.get(),
        };
        self.blocking(move |bot| bot.panel.community.set_quest_post(id, post))
            .await
            .map_err(|_| Failure::Later)
    }

    async fn show_rule(self: &Arc<Self>, id: u64) -> Result<(), Failure> {
        let loaded = self.blocking(move |bot| bot.panel.community.rule(id)).await;
        let rule = loaded.map_err(|_| Failure::Never)?;
        let settings = self.panel.community.settings();
        let view = View::new(rules::public_text(&rule, settings.language));
        if let Some(post) = rule.post {
            match self.update_post(post, &view).await {
                Err(Failure::Gone) => {}
                result => return result,
            }
        }
        let forum = settings.rules_forum.and_then(Id::new_checked);
        let (Some(forum), Some(version)) = (forum, rule.published()) else {
            return Ok(());
        };
        let thread = self
            .client
            .create_forum_thread(forum, &version.text.title)
            .message()
            .content(&view.post_text())
            .allowed_mentions(Some(&AllowedMentions::default()))
            .await?
            .model()
            .await?;
        let post = Post {
            channel: thread.channel.id.get(),
            message: thread.message.id.get(),
        };
        self.blocking(move |bot| bot.panel.community.set_rule_post(id, post))
            .await
            .map_err(|_| Failure::Later)
    }

    async fn update_post(&self, post: Post, view: &View) -> Result<(), Failure> {
        let channel = Id::new_checked(post.channel).ok_or(Failure::Gone)?;
        let message = Id::new_checked(post.message).ok_or(Failure::Gone)?;
        let rows: &[Component] = &view.rows;
        self.client
            .update_message(channel, message)
            .content(Some(&view.post_text()))
            .components(Some(rows))
            .allowed_mentions(Some(&AllowedMentions::default()))
            .await?;
        Ok(())
    }
}
