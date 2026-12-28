//! Sends what the core has queued: private messages, quest posts and rules.
//! Also processes deadlines. Runs next to the event loop.
use super::{
    beyond, quests, rules,
    ui::{Source, View},
    Bot,
};
use anyhow::Result;
use std::{collections::HashSet, sync::Arc, time::Duration};
use twilight_http::error::ErrorType;
use twilight_model::{
    channel::message::{AllowedMentions, Component},
    id::Id,
};
use westmarch_core::{
    briefing::Checked,
    guild::{now, Pending, Task},
    quests::Post,
    rules::Rule,
};

/// How often deadlines are checked and failed deliveries repeated.
const INTERVAL: Duration = Duration::from_secs(30);

/// After so many errors of Discord in one round, the problem is not the task.
const MAX_SKIPPED: usize = 10;

/// Why something was not delivered.
enum Failure {
    /// Nothing can be delivered at the moment: keep all tasks and try again.
    Later,
    /// Discord failed with this task: keep it, but go on with the others.
    Skip,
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
                500..=599 => Self::Skip,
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
        // A problem with a deadline must not hold back finished messages.
        let due = self
            .blocking(|bot| bot.panel.community.process_due(now()))
            .await;
        let mut tasks = self
            .blocking(|bot| bot.panel.community.pending_tasks())
            .await?;
        // Loading characters takes a while, so nothing else waits for it.
        tasks.sort_by_key(|pending| matches!(pending.task, Task::Brief { .. }));
        // Several changes of the same post need only one update, the last one.
        let mut newer = HashSet::new();
        let mut superseded = Vec::new();
        for pending in tasks.iter().rev() {
            let post = match pending.task {
                Task::ShowQuest(id) => Some((0, id)),
                Task::ShowRule(id) => Some((1, id)),
                Task::Notify { .. } | Task::Post { .. } | Task::Brief { .. } => None,
            };
            if post.is_some_and(|post| !newer.insert(post)) {
                superseded.push(pending.id);
            }
        }
        let mut skipped = 0;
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
                Err(Failure::Later) => return due,
                Err(Failure::Skip) => {
                    skipped += 1;
                    if skipped == MAX_SKIPPED {
                        return due;
                    }
                    continue;
                }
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
        due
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
            Task::Post { channel, text } => self.post(*channel, text).await,
            Task::Brief { quest, characters } => {
                self.brief(pending.id, *quest, characters.clone()).await
            }
            Task::ShowQuest(id) => self.show_quest(*id).await,
            Task::ShowRule(id) => self.show_rule(*id).await,
        }
    }

    /// NOTE: D&D Beyond is contacted once per character and session, as decided
    /// by the owner. Missing sheets are mentioned, not loaded again.
    async fn brief(
        self: &Arc<Self>,
        task: u64,
        quest: u64,
        characters: Vec<u64>,
    ) -> Result<(), Failure> {
        let characters = self
            .blocking(move |bot| bot.panel.community.briefing(quest, &characters))
            .await
            .map_err(|_| Failure::Skip)?;
        // All at once: other messages wait meanwhile, and a slow D&D Beyond
        // would otherwise hold them back for half a minute per character.
        let loading: Vec<_> = characters
            .into_iter()
            .map(|character| {
                let source = character.beyond_id.map(Source::Link);
                let sheet = source.map(|source| tokio::spawn(beyond::load(source)));
                (character, sheet)
            })
            .collect();
        let mut checked = Vec::new();
        for (character, sheet) in loading {
            let sheet = match sheet {
                Some(sheet) => sheet.await.ok().and_then(Result::ok),
                None => None,
            };
            checked.push(Checked { character, sheet });
        }
        self.blocking(move |bot| bot.panel.community.finish_briefing(task, quest, &checked))
            .await
            .map_err(|_| Failure::Skip)?;
        // Deliver the new messages at once.
        self.changed.notify_one();
        Ok(())
    }

    async fn post(&self, channel: u64, text: &str) -> Result<(), Failure> {
        let channel = Id::new_checked(channel).ok_or(Failure::Never)?;
        self.client
            .create_message(channel)
            .content(text)
            .allowed_mentions(Some(&AllowedMentions::default()))
            .await?;
        Ok(())
    }

    async fn notify(&self, user: u64, text: &str) -> Result<(), Failure> {
        // NOTE: Real people are in the data of a test. The message waits in the
        // main menu of the test server.
        if self.panel.community.settings().test {
            return Err(Failure::Never);
        }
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
            match self.update_rule_post(&rule, post, &view).await {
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

    /// NOTE: Discord archives quiet threads and then refuses to edit their
    /// messages, so the thread has to be opened again first.
    async fn update_rule_post(&self, rule: &Rule, post: Post, view: &View) -> Result<(), Failure> {
        let thread = Id::new_checked(post.channel).ok_or(Failure::Gone)?;
        let mut open = self.client.update_thread(thread).archived(false);
        if let Some(title) = rule.new_title() {
            open = open.name(title);
        }
        open.await?;
        self.update_post(post, view).await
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
