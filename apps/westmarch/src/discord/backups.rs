//! Page about backups for administrators, `wm:n:<action>:0`, and the automatic
//! backups. The work itself is done by `westmarch_core::backups`.
use super::{
    characters::{home_button, unknown},
    panel::Panel,
    ui::{button, field, line, Context, Form, Input, Reply, View, Work},
    Bot,
};
use anyhow::Result;
use std::{sync::Arc, time::Duration};
use twilight_model::channel::message::component::ButtonStyle;
use westmarch_core::{
    backups::{Backups, Saved},
    guild::{now, refusal, Actor, Refusal},
    settings::{Feature, Settings},
};

/// How often the bot looks whether a backup is due.
const INTERVAL: Duration = Duration::from_secs(10 * 60);
/// Pause after a failure, so that a full disk is not written to all the time.
const PAUSE: Duration = Duration::from_secs(60 * 60);
const SHOWN: usize = 5;

fn require_admin(actor: &Actor) -> Result<()> {
    if actor.admin {
        return Ok(());
    }
    Err(refusal(
        "Sicherungen sehen nur Administratoren.",
        "Only administrators can see backups.",
    ))
}

pub fn handle(cx: &Context, backups: &Backups, action: &str) -> Result<Reply> {
    require_admin(&cx.actor)?;
    match action {
        "show" => overview(cx, backups, "").map(Reply::Show),
        "now" => Ok(Reply::Work(Work::Backup)),
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

/// One line about the automatic backups.
fn schedule(cx: &Context) -> String {
    if !cx.settings.has(Feature::Backups) {
        let off = cx.t(
            "Automatische Sicherungen sind aus. Einschalten geht unter **Einstellungen**.",
            "Automatic backups are off. Switch them on under **Settings**.",
        );
        return off.into();
    }
    let settings = &cx.settings.backups;
    let days = settings.every_days;
    let often = match days {
        1 => cx.t("jeden Tag", "every day").to_owned(),
        _ => cx
            .t("alle {} Tage", "every {} days")
            .replace("{}", &days.to_string()),
    };
    let text = cx.t(
        "Automatisch {often}; die neuesten {keep} bleiben.",
        "Automatically {often}; the newest {keep} are kept.",
    );
    text.replace("{often}", &often)
        .replace("{keep}", &settings.keep.to_string())
}

fn overview(cx: &Context, backups: &Backups, notice: &str) -> Result<View> {
    let mut text = cx.t("**Sicherungen**", "**Backups**").to_owned();
    if !notice.is_empty() {
        text.push_str(&format!("\n{notice}"));
    }
    text.push('\n');
    text.push_str(&schedule(cx));
    if backups.has_failed() {
        text.push_str(cx.t(
            "\n\n⚠️ Die letzte Sicherung hat nicht funktioniert. Bitte prüfen, ob genug Platz frei ist und ob der Datenträger angeschlossen ist. Den Grund zeigt das Terminal des Bots.",
            "\n\n⚠️ The last backup did not work. Please check whether there is enough free space and whether the disk is connected. The terminal of the bot shows the reason.",
        ));
    }
    let list = backups.list()?;
    if list.is_empty() {
        text.push_str(cx.t("\n\nNoch keine Sicherung.", "\n\nNo backup yet."));
    } else {
        let count = list.len();
        text.push_str(&format!("\n\n{} {count}", cx.t("Vorhanden:", "Available:")));
    }
    for backup in list.iter().rev().take(SHOWN) {
        text.push_str(&format!("\n• <t:{0}:f> (<t:{0}:R>)", backup.time));
    }
    text.push_str(if backups.is_elsewhere() {
        cx.t(
            "\n\nSie liegen im Ordner, den der Betreiber gewählt hat.",
            "\n\nThey are in the folder the operator has chosen.",
        )
    } else {
        cx.t(
            "\n\nSie liegen im Ordner `backups` neben den Daten. Geht der Datenträger kaputt, sind auch sie weg; die Anleitung erklärt, wie man einen anderen nimmt.",
            "\n\nThey are in the folder `backups` next to the data. If the disk breaks, they are gone too; the guide explains how to use another one.",
        )
    });
    text.push_str(cx.t(
        " Zurückholen geht nur auf dem Computer des Bots: `westmarch data restore`.",
        " Restoring is possible only on the computer of the bot: `westmarch data restore`.",
    ));
    let secondary = |id: &str, de, en| button(id, cx.t(de, en), ButtonStyle::Secondary);
    Ok(View::new(text).buttons(vec![
        button(
            "wm:n:now:0",
            cx.t("Jetzt sichern", "Back up now"),
            ButtonStyle::Primary,
        ),
        secondary("wm:s:ask-backups:0", "Häufigkeit", "Frequency"),
        home_button(cx),
    ]))
}

/// Settings for administrators, opened and saved through `admin.rs`.
pub fn frequency_form(cx: &Context) -> Form {
    let settings = &cx.settings.backups;
    Form {
        id: "wm:s:backups:0".into(),
        title: cx.t("Sicherungen", "Backups").into(),
        fields: vec![
            field(
                cx.t("Alle wie viele Tage", "Every how many days"),
                "1–30",
                line("days", settings.every_days.to_string(), true, 2),
            ),
            field(
                cx.t("Wie viele behalten", "How many to keep"),
                cx.t(
                    "1–100; ältere löscht der Bot",
                    "1–100; the bot deletes older ones",
                ),
                line("keep", settings.keep.to_string(), true, 3),
            ),
        ],
    }
}

pub fn read_frequency_form(settings: &mut Settings, input: &Input) -> Result<()> {
    settings.backups.every_days = input.number("days")?;
    settings.backups.keep = input.number("keep")?;
    Ok(())
}

/// For the terminal. NOTE: Contains only paths and errors of the disk.
fn report(result: &Result<Option<Saved>>) {
    match result {
        Ok(Some(saved)) => {
            println!("Backup saved: {}", saved.backup.name);
            if saved.missing_maps > 0 {
                eprintln!("Backup: {} map images are missing.", saved.missing_maps);
            }
        }
        Ok(None) => {}
        Err(error) => eprintln!("Backup failed: {error:#}"),
    }
}

impl Panel {
    /// The button for a backup by hand.
    pub fn back_up(&self, actor: Actor) -> View {
        self.after_work(actor, |cx| {
            // The permission may be gone since the page was shown.
            require_admin(&cx.actor)?;
            let result = self.community.back_up(&self.backups, now()).map(Some);
            report(&result);
            let notice = match result {
                Ok(Some(saved)) if saved.missing_maps > 0 => cx.t(
                    "✅ Gesichert. Bilder mancher Karten fehlen schon auf dem Datenträger des Bots.",
                    "✅ Saved. Images of some maps are already missing on the disk of the bot.",
                ),
                Ok(_) => cx.t("✅ Gesichert.", "✅ Saved."),
                // Somebody else is faster. That is not a problem.
                Err(error) if error.is::<Refusal>() => return Err(error),
                // The page itself explains what to check.
                Err(_) => "",
            };
            overview(cx, &self.backups, notice)
        })
    }

    /// Whether it worked, or nothing was to be done.
    fn back_up_if_due(&self) -> bool {
        let result = self.community.back_up_if_due(&self.backups, now());
        report(&result);
        result.is_ok()
    }
}

/// Runs until the bot stops.
pub async fn run(bot: Arc<Bot>) {
    loop {
        let copy = Arc::clone(&bot);
        let work = tokio::task::spawn_blocking(move || copy.panel.back_up_if_due());
        let worked = work.await.unwrap_or(false);
        if !worked {
            // Send the message about it.
            bot.changed.notify_one();
        }
        tokio::time::sleep(if worked { INTERVAL } else { PAUSE }).await;
    }
}
