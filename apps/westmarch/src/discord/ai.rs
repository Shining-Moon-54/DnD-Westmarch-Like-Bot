//! Questions to the AI and orders for it, `wm:i:<action>:<number>`.
//!
//! NOTE: Two separate paths, see `westmarch_core::ai`. An answer to a question
//! becomes the text of a page and nothing else. Only `ordered` looks for
//! commands, and only a click of an administrator carries them out.
use super::{
    characters::{home_button, unknown},
    panel::Panel,
    ui::{button, field, line, paragraph, Context, Form, Input, Reply, View, Work},
    Bot,
};
use crate::{ai::Provider, module_cli};
use anyhow::Result;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
use twilight_model::channel::message::component::ButtonStyle;
use westmarch_core::{
    ai::{read_plan, Command, Prompt, MAX_ORDER, MAX_QUESTION},
    guild::{now, refusal, Actor},
    settings::Settings,
};

/// How long a proposal can be confirmed.
const LIFETIME: Duration = Duration::from_secs(15 * 60);

/// Proposals that wait for a click. Only in memory: after a restart, the order
/// has to be given again.
#[derive(Default)]
pub struct Plans(Mutex<Waiting>);

#[derive(Default)]
struct Waiting {
    last: u64,
    /// The latest proposal for each administrator.
    plans: HashMap<u64, (u64, Instant, Vec<Command>)>,
}

impl Plans {
    fn add(&self, user: u64, commands: Vec<Command>) -> u64 {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.last += 1;
        let number = waiting.last;
        waiting
            .plans
            .insert(user, (number, Instant::now(), commands));
        number
    }

    /// NOTE: Taken out, so that a second click cannot repeat it.
    fn take(&self, user: u64, number: u64) -> Option<Vec<Command>> {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let is_current = |(own, since, _): &(u64, Instant, Vec<Command>)| {
            *own == number && since.elapsed() < LIFETIME
        };
        if !waiting.plans.get(&user).is_some_and(is_current) {
            return None;
        }
        waiting.plans.remove(&user).map(|(_, _, commands)| commands)
    }
}

/// What to do with the AI while Discord waits.
pub enum Task {
    Question(String),
    Order(String),
    CarryOut(Vec<Command>),
}

pub fn handle(
    cx: &Context,
    panel: &Panel,
    action: &str,
    number: u64,
    input: &Input,
) -> Result<Reply> {
    let work = |task| Ok(Reply::Work(Work::Ai(task)));
    if matches!(action, "order" | "send-order" | "do" | "drop") && !cx.actor.admin {
        return Err(refusal(
            "Befehle an die KI dürfen nur Administratoren geben. Fragen darf jeder.",
            "Only administrators can give orders to the AI. Everyone can ask.",
        ));
    }
    match action {
        "show" => Ok(Reply::Show(start(cx, panel, ""))),
        "ask" => Ok(Reply::Ask(text_form(
            "send-question",
            cx.t("Frage an die KI", "Question to the AI"),
            cx.t(
                "Regeln, Quests, eigene Charaktere und mehr",
                "Rules, quests, own characters and more",
            ),
            MAX_QUESTION,
        ))),
        "order" => Ok(Reply::Ask(text_form(
            "send-order",
            cx.t("Befehl an die KI", "Order for the AI"),
            cx.t(
                "Du siehst zuerst einen Vorschlag und bestätigst ihn",
                "You see a proposal first and confirm it",
            ),
            MAX_ORDER,
        ))),
        "send-question" => work(Task::Question(input.text("text").into())),
        "send-order" => work(Task::Order(input.text("text").into())),
        "do" => match panel.plans.take(cx.actor.user, number) {
            Some(commands) => work(Task::CarryOut(commands)),
            None => Ok(Reply::Say(expired(cx))),
        },
        "drop" => {
            panel.plans.take(cx.actor.user, number);
            let dropped = cx.t("Nichts wurde geändert.", "Nothing was changed.");
            Ok(Reply::Show(start(cx, panel, dropped)))
        }
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

fn expired(cx: &Context) -> String {
    cx.t(
        "Dieser Vorschlag gilt nicht mehr. Bitte den Befehl noch einmal geben.",
        "This proposal is no longer valid. Please give the order again.",
    )
    .into()
}

fn text_form(action: &str, title: &str, hint: &str, max: usize) -> Form {
    let max = u16::try_from(max).unwrap_or(u16::MAX);
    Form {
        id: format!("wm:i:{action}:0"),
        title: title.into(),
        fields: vec![field(title, hint, paragraph("text", "", true, max))],
    }
}

/// Buttons below every page about the AI.
fn buttons(cx: &Context) -> Vec<twilight_model::channel::message::Component> {
    let secondary = |id: &str, de, en| button(id, cx.t(de, en), ButtonStyle::Secondary);
    let ask = cx.t("Frage stellen", "Ask a question");
    let mut buttons = vec![button("wm:i:ask:0", ask, ButtonStyle::Primary)];
    if cx.actor.admin {
        buttons.push(secondary("wm:i:order:0", "Befehl geben", "Give an order"));
        buttons.push(secondary("wm:s:ask-ai:0", "Limits", "Limits"));
    }
    buttons.push(home_button(cx));
    buttons
}

fn start(cx: &Context, panel: &Panel, notice: &str) -> View {
    let mut text = cx.t("**KI**", "**AI**").to_owned();
    let Some(provider) = &panel.ai else {
        text.push('\n');
        text.push_str(if cx.actor.admin {
            cx.t(
                "Es fehlt noch ein Anbieter. Auf dem Computer des Bots `westmarch ai setup` ausführen und den Bot neu starten.",
                "A provider is still missing. Run `westmarch ai setup` on the computer of the bot and restart the bot.",
            )
        } else {
            cx.t(
                "Die KI ist noch nicht eingerichtet.",
                "The AI is not configured yet.",
            )
        });
        return View::new(text).buttons(vec![home_button(cx)]);
    };
    // NOTE: People must know this before they type something.
    text.push_str(&format!(
        "\n{}\n\n{} **{}**{}",
        cx.t(
            "Frag nach Regeln, Quests, deinen Charakteren oder Ideen. Fragen verändern nie etwas.",
            "Ask about rules, quests, your characters or for ideas. Questions never change anything.",
        ),
        cx.t("Deine Frage geht an", "Your question is sent to"),
        provider.host(),
        cx.t(
            ", zusammen mit deinen Charakteren und den Texten, die alle lesen können. Dein Discord-Name ist nicht dabei. Schreib nichts Privates hinein.",
            ", together with your characters and the texts everyone can read. Your Discord name is not included. Do not write anything private.",
        ),
    ));
    if !notice.is_empty() {
        text.push_str(&format!("\n\n{notice}"));
    }
    View::new(text).buttons(buttons(cx))
}

/// Settings for administrators, opened and saved through `admin.rs`.
pub fn limit_form(cx: &Context) -> Form {
    let ai = &cx.settings.ai;
    Form {
        id: "wm:s:ai:0".into(),
        title: cx.t("Limits der KI", "Limits of the AI").into(),
        fields: vec![
            field(
                cx.t("Anfragen je Person und Tag", "Requests per person and day"),
                cx.t("0 = keine", "0 = none"),
                line("person", ai.per_person.to_string(), true, 6),
            ),
            field(
                cx.t("Anfragen aller am Tag", "Requests of everyone per day"),
                cx.t(
                    "Begrenzt die Kosten; auch Befehle zählen",
                    "Limits the costs; orders count too",
                ),
                line("day", ai.per_day.to_string(), true, 6),
            ),
        ],
    }
}

pub fn read_limit_form(settings: &mut Settings, input: &Input) -> Result<()> {
    settings.ai.per_person = input.number("person")?;
    settings.ai.per_day = input.number("day")?;
    Ok(())
}

/// NOTE: A player could have written a quest that makes the AI show a link with
/// a false name. This way, everyone sees where a link leads.
fn show_links(answer: &str) -> String {
    answer.replace("](", "] (")
}

fn answered(cx: &Context, answer: &str) -> View {
    let hint = cx.t(
        "Antwort der KI. Sie kann falsch sein; es gelten die Regeln auf dem Server.",
        "Answer of the AI. It can be wrong; the rules of the server count.",
    );
    View::new(format!("{}\n\n-# {hint}", show_links(answer))).buttons(buttons(cx))
}

/// Show what the AI proposes. Nothing has happened yet.
fn ordered(cx: &Context, panel: &Panel, order: &str, answer: &str) -> Result<View> {
    let plan = read_plan(answer, order)?;
    let mut text = show_links(&plan.remark);
    if plan.commands.is_empty() {
        if text.trim().is_empty() {
            text = cx
                .t("Die KI schlägt nichts vor.", "The AI proposes nothing.")
                .into();
        }
        return Ok(View::new(text).buttons(buttons(cx)));
    }
    text.push_str(cx.t(
        "\n\n**Vorschlag der KI.** Bitte genau lesen; erst nach deiner Bestätigung passiert etwas:",
        "\n\n**Proposal of the AI.** Please read it carefully; nothing happens before you confirm:",
    ));
    for (number, command) in plan.commands.iter().enumerate() {
        text.push_str(&format!("\n\n{}. {}", number + 1, command.text(cx.lang())));
    }
    let number = panel.plans.add(cx.actor.user, plan.commands);
    Ok(View::new(text).buttons(vec![
        button(
            format!("wm:i:do:{number}"),
            cx.t("So ausführen", "Carry it out"),
            ButtonStyle::Success,
        ),
        button(
            format!("wm:i:drop:{number}"),
            cx.t("Verwerfen", "Discard"),
            ButtonStyle::Secondary,
        ),
    ]))
}

fn carried_out(cx: &Context, panel: &Panel, results: &[Result<()>]) -> View {
    let mut text = cx.t("**Ergebnis**", "**Result**").to_owned();
    for (number, result) in results.iter().enumerate() {
        let line = match result {
            Ok(()) => cx.t("✅ erledigt", "✅ done").to_owned(),
            Err(error) => format!("❌ {}", panel.explain(error)),
        };
        text.push_str(&format!("\n{}. {line}", number + 1));
    }
    View::new(text).buttons(buttons(cx))
}

impl Bot {
    /// Runs in a separate thread, because it uses the database.
    async fn on_disk<T: Send + 'static>(
        self: &Arc<Self>,
        work: impl FnOnce(&Panel) -> T + Send + 'static,
    ) -> Result<T> {
        let bot = Arc::clone(self);
        Ok(tokio::task::spawn_blocking(move || work(&bot.panel)).await?)
    }

    async fn ask_provider(
        self: &Arc<Self>,
        prepare: impl FnOnce(&Panel) -> Result<Prompt> + Send + 'static,
    ) -> Result<String> {
        let provider: &Provider = self.panel.ai.as_ref().ok_or_else(|| {
            refusal(
                "Die KI ist noch nicht eingerichtet.",
                "The AI is not configured yet.",
            )
        })?;
        let prompt = self.on_disk(prepare).await??;
        provider.ask(&prompt).await
    }

    pub async fn work_with_ai(self: &Arc<Self>, task: Task, actor: Actor) -> Result<View> {
        match task {
            Task::Question(question) => {
                let person = actor.clone();
                let answer = self
                    .ask_provider(move |panel| panel.community.ask_ai(&person, &question, now()))
                    .await;
                self.on_disk(|panel| panel.after_work(actor, |cx| Ok(answered(cx, &answer?))))
                    .await
            }
            Task::Order(order) => {
                let (person, copy) = (actor.clone(), order.clone());
                let answer = self
                    .ask_provider(move |panel| panel.community.order_ai(&person, &copy, now()))
                    .await;
                self.on_disk(move |panel| {
                    panel.after_work(actor, |cx| ordered(cx, panel, &order, &answer?))
                })
                .await
            }
            Task::CarryOut(commands) => {
                let mut results = Vec::new();
                for command in commands {
                    let person = actor.clone();
                    results.push(match command {
                        Command::InstallModule { url, sha256 } => {
                            self.install_module(&person, &url, sha256).await
                        }
                        command => {
                            let run =
                                move |panel: &Panel| panel.community.carry_out(&person, &command);
                            self.on_disk(run).await?
                        }
                    });
                }
                self.on_disk(move |panel| {
                    panel.after_work(actor, |cx| Ok(carried_out(cx, panel, &results)))
                })
                .await
            }
        }
    }

    /// NOTE: The only way to install a module without the terminal. The
    /// administrator has written address and checksum into the order, and the
    /// module stays disabled until somebody has seen its permissions.
    async fn install_module(
        self: &Arc<Self>,
        actor: &Actor,
        url: &str,
        sha256: String,
    ) -> Result<()> {
        let failed = |_| {
            refusal(
                "Das Modul ließ sich nicht installieren. Bitte Adresse (nur GitHub) und Prüfsumme kontrollieren. Ein bereits installiertes Modul wird so nicht aktualisiert.",
                "The module could not be installed. Please check address (GitHub only) and checksum. A module that is already installed is not updated this way.",
            )
        };
        if !actor.admin {
            return Err(refusal(
                "Module dürfen nur Administratoren installieren.",
                "Only administrators can install modules.",
            ));
        }
        let package = module_cli::download(url).await.map_err(failed)?;
        let install = move |panel: &Panel| panel.modules.install(&package, &sha256);
        self.on_disk(install).await?.map_err(failed)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proposals_work_once_and_only_for_their_administrator() {
        let plans = Plans::default();
        let old = plans.add(1, Vec::new());
        let number = plans.add(1, Vec::new());
        assert!(plans.take(1, old).is_none());
        assert!(plans.take(2, number).is_none());
        assert!(plans.take(1, number).is_some());
        assert!(plans.take(1, number).is_none());
    }
}
