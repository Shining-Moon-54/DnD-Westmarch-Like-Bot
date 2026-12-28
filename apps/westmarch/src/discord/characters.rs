//! Pages for characters: players' own ones and the review by moderators.
use super::{
    economy::goods_text,
    ui::{
        button, field, line, menu, note, option, paragraph, Context, Form, Input, Purpose, Reply,
        Source, View, Work,
    },
};
use anyhow::Result;
use twilight_model::channel::message::component::{ButtonStyle, Component};
use twilight_util::builder::message::FileUploadBuilder;
use westmarch_core::{
    beyond::{Entry, ListMatch, Verdict},
    characters::{Character, CharacterStatus, Decision, LevelCheck, Review, Sheet, Version},
    guild::Reason,
    settings::{Feature, Right},
};

/// Buttons and forms of players, `wm:c:<action>:<character>`.
pub fn handle(cx: &Context, action: &str, id: u64, input: &Input) -> Result<Reply> {
    let page = |character: Character| Ok(Reply::Show(details(cx, &character)?));
    let own = || cx.guild.own_character(&cx.actor, id);
    match action {
        "list" => list(cx).map(Reply::Show),
        "pick" => page(cx.guild.own_character(&cx.actor, chosen(input)?)?),
        "show" => page(own()?),
        "new" => Ok(Reply::Ask(sheet_form(cx, "wm:c:create:0", None))),
        "create" => page(cx.guild.create_character(&cx.actor, sheet(input)?)?),
        "edit" => Ok(Reply::Ask(sheet_form(
            cx,
            &format!("wm:c:save:{id}"),
            Some(&own()?),
        ))),
        "save" => page(cx.guild.edit_character(&cx.actor, id, sheet(input)?)?),
        "import" => Ok(Reply::Ask(import_form(cx, "create", 0, None))),
        "reimport" => Ok(Reply::Ask(import_form(cx, "edit", id, own()?.beyond_id))),
        "load-create" => Ok(Reply::Work(Work::Character(
            Source::from_input(input)?,
            Purpose::Create,
        ))),
        "load-edit" => Ok(Reply::Work(Work::Character(
            Source::from_input(input)?,
            Purpose::Edit(id),
        ))),
        "load-level" => Ok(Reply::Work(Work::Character(
            Source::from_input(input)?,
            Purpose::LevelUp(id),
        ))),
        "history" => history(cx, id).map(Reply::Show),
        "retire" => Ok(Reply::Show(confirm_retire(cx, &own()?))),
        "retired" => {
            cx.guild.retire_character(&cx.actor, id)?;
            list(cx).map(Reply::Show)
        }
        "level" => level_check(cx, id),
        "level-start" => {
            cx.guild.start_level_up(&cx.actor, id)?;
            page(own()?)
        }
        "level-cancel" => {
            cx.guild.cancel_level_up(&cx.actor, id)?;
            page(own()?)
        }
        "level-finish" => match own()?.beyond_id {
            Some(beyond) => Ok(Reply::Ask(import_form(cx, "level", id, Some(beyond)))),
            None => page(cx.guild.finish_level_up(&cx.actor, id, None)?),
        },
        "transfer" => Ok(Reply::Ask(transfer_form(cx, id)?)),
        "transferred" => {
            let amount = input.number("amount")?;
            page(cx.guild.transfer_dm_xp(&cx.actor, id, amount)?)
        }
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

pub fn unknown(cx: &Context) -> String {
    cx.t("Unbekannte Aktion.", "Unknown action.").into()
}

/// The number chosen from a menu.
pub fn chosen(input: &Input) -> Result<u64> {
    super::ui::parse_number(input.values.first().map_or("", String::as_str))
}

/// Use data loaded from D&D Beyond.
pub fn loaded(cx: &Context, purpose: Purpose, sheet: Result<Sheet>) -> Result<View> {
    let character = match purpose {
        Purpose::Create => cx.guild.create_character(&cx.actor, sheet?)?,
        Purpose::Edit(id) => cx.guild.edit_character(&cx.actor, id, sheet?)?,
        Purpose::LevelUp(id) => cx.guild.finish_level_up(&cx.actor, id, Some(sheet?))?,
        Purpose::Approve { id, revision } => return approve_loaded(cx, id, revision, sheet),
    };
    details(cx, &character)
}

fn status(cx: &Context, status: CharacterStatus) -> &'static str {
    let (de, en) = match status {
        CharacterStatus::Pending => ("🕓 wartet auf Prüfung", "🕓 waiting for review"),
        CharacterStatus::NeedsChanges => ("✏️ Änderungen nötig", "✏️ needs changes"),
        CharacterStatus::Approved => ("✅ freigegeben", "✅ approved"),
        CharacterStatus::Rejected => ("⛔ abgelehnt", "⛔ rejected"),
        CharacterStatus::Retired => ("💤 im Ruhestand", "💤 retired"),
    };
    cx.lang().text(de, en)
}

fn character_menu(cx: &Context, id: &str, characters: &[Character]) -> Option<Component> {
    let options: Vec<_> = characters
        .iter()
        .map(|c| {
            let about = format!(
                "Level {} · {} · {}",
                c.level,
                c.classes,
                status(cx, c.status)
            );
            option(&c.name, &about, c.id.to_string())
        })
        .collect();
    let placeholder = cx.t("Charakter öffnen …", "Open a character …");
    (!options.is_empty()).then(|| menu(id, placeholder, options).into())
}

fn list(cx: &Context) -> Result<View> {
    let characters = cx.guild.own_characters(&cx.actor)?;
    let mut view = View::new(cx.t("**Deine Charaktere**", "**Your characters**"));
    if characters.is_empty() {
        view.text.push_str(cx.t(
            "\nDu hast noch keinen Charakter angelegt.",
            "\nYou have not created a character yet.",
        ));
    }
    let dm_xp = cx.guild.account(cx.actor.user)?.dm_xp;
    if dm_xp > 0 {
        view.text.push_str(&format!("\nDM-XP: {dm_xp}"));
    }
    if let Some(menu) = character_menu(cx, "wm:c:pick:0", &characters) {
        view = view.row(menu);
    }
    Ok(view.buttons(vec![
        button(
            "wm:c:import:0",
            cx.t("Von D&D Beyond", "From D&D Beyond"),
            ButtonStyle::Primary,
        ),
        button(
            "wm:c:new:0",
            cx.t("Von Hand anlegen", "Create by hand"),
            ButtonStyle::Secondary,
        ),
        button(
            "wm:v:boundaries:0",
            cx.t("Kontoweite Spielgrenzen", "Account safety boundaries"),
            ButtonStyle::Secondary,
        ),
        home_button(cx),
    ]))
}

pub fn home_button(cx: &Context) -> Component {
    button(
        "wm:home:0:0",
        cx.t("Hauptmenü", "Main menu"),
        ButtonStyle::Secondary,
    )
}

/// `▰▰▰▱▱▱▱▱▱▱ 14/25 XP`. Only shows numbers; it never checks a level-up.
fn progress(xp: u64, cost: u64) -> String {
    let filled = (xp * 10).checked_div(cost).map_or(10, |part| part.min(10));
    let bar = |sign: &str, count: u64| sign.repeat(usize::try_from(count).unwrap_or(0));
    format!(
        "{}{} {xp}/{cost} XP",
        bar("▰", filled),
        bar("▱", 10 - filled)
    )
}

fn description(cx: &Context, c: &Character) -> Result<String> {
    let mut text = format!(
        "**{}** · Level {}\n{}\n{}",
        c.name,
        c.level,
        c.classes,
        status(cx, c.status)
    );
    if !c.review_note.is_empty() {
        text.push_str(&format!("\n> {}", c.review_note.replace('\n', "\n> ")));
    }
    if let Some(id) = c.beyond_id {
        text.push_str(&format!("\n<https://www.dndbeyond.com/characters/{id}>"));
    }
    text.push('\n');
    text.push_str(&match cx.settings.level_cost(c.level) {
        Some(cost) => progress(c.xp, cost),
        None => format!("{} XP", c.xp),
    });
    if cx.settings.has(Feature::Economy) {
        text.push_str(&goods_text(cx, &c.goods)?);
    }
    Ok(text)
}

fn details(cx: &Context, c: &Character) -> Result<View> {
    let mut text = description(cx, c)?;
    let mut buttons = Vec::new();
    let mut add = |action: &str, de, en, style| {
        buttons.push(button(
            format!("wm:c:{action}:{}", c.id),
            cx.t(de, en),
            style,
        ));
    };
    match (c.status, c.level_up) {
        (CharacterStatus::Pending | CharacterStatus::NeedsChanges, _) => {
            if c.beyond_id.is_some() {
                add("reimport", "Neu laden", "Load again", ButtonStyle::Primary);
            } else {
                add("edit", "Bearbeiten", "Edit", ButtonStyle::Primary);
            }
        }
        (CharacterStatus::Approved, Some(open)) => {
            text.push_str(&cx.t(
                "\n\n⬆️ **Aufstieg auf Level {level} für {cost} XP offen.** Der Aufstieg muss manuell auf D&D Beyond (Milestone) durchgeführt werden. Der Bot verändert deinen Charakterbogen nicht. Schließe den Aufstieg danach hier ab.",
                "\n\n⬆️ **Level-up to level {level} for {cost} XP is open.** You have to level up manually on D&D Beyond (milestone). The bot does not change your character sheet. Finish the level-up here afterwards.",
            ).replace("{level}", &open.target.to_string()).replace("{cost}", &open.cost.to_string()));
            add(
                "level-finish",
                "Aufstieg abschließen",
                "Finish level-up",
                ButtonStyle::Success,
            );
            add(
                "level-cancel",
                "Aufstieg abbrechen",
                "Cancel level-up",
                ButtonStyle::Secondary,
            );
        }
        (CharacterStatus::Approved, None) => {
            add(
                "level",
                "Aufstieg prüfen",
                "Check level-up",
                ButtonStyle::Primary,
            );
        }
        _ => {}
    }
    if c.status == CharacterStatus::Approved {
        add(
            "history",
            "XP-Verlauf",
            "XP history",
            ButtonStyle::Secondary,
        );
        if cx.settings.dm_xp_transfer && cx.guild.account(cx.actor.user)?.dm_xp > 0 {
            add(
                "transfer",
                "DM-XP übertragen",
                "Transfer DM XP",
                ButtonStyle::Secondary,
            );
        }
    }
    if cx.settings.has(Feature::Shop) && !c.goods.items.is_empty() {
        buttons.push(button(
            format!("wm:b:inventory:{}", c.id),
            cx.t("Inventar", "Inventory"),
            ButtonStyle::Secondary,
        ));
    }
    let mut add = |action: &str, de, en, style| {
        let id = format!("wm:c:{action}:{}", c.id);
        buttons.push(button(id, cx.t(de, en), style));
    };
    add("retire", "Ruhestand", "Retire", ButtonStyle::Danger);
    add("list", "Zurück", "Back", ButtonStyle::Secondary);
    buttons.push(button(
        format!("wm:v:boundaries:{}", c.id),
        cx.t("Spielgrenzen", "Safety boundaries"),
        ButtonStyle::Secondary,
    ));
    Ok(View::new(text).buttons(buttons))
}

fn sheet_form(cx: &Context, id: &str, old: Option<&Character>) -> Form {
    let value = |f: fn(&Character) -> String| old.map(f).unwrap_or_default();
    Form {
        id: id.into(),
        title: cx.t("Charakter", "Character").into(),
        fields: vec![
            field(
                "Name",
                "",
                line("name", value(|c| c.name.clone()), true, 80),
            ),
            field(
                cx.t("Klassen", "Classes"),
                cx.t(
                    "Beispiel: Kämpfer 3 / Schurke 2",
                    "Example: Fighter 3 / Rogue 2",
                ),
                line("classes", value(|c| c.classes.clone()), true, 100),
            ),
            field(
                cx.t("Gesamtlevel", "Total level"),
                "",
                line("level", value(|c| c.level.to_string()), true, 3),
            ),
        ],
    }
}

fn sheet(input: &Input) -> Result<Sheet> {
    Ok(Sheet {
        name: input.text("name").into(),
        classes: input.text("classes").into(),
        level: input.number("level")?,
        beyond_id: None,
        contents: None,
    })
}

fn import_form(cx: &Context, purpose: &str, id: u64, beyond: Option<u64>) -> Form {
    let link = beyond.map(|id| format!("https://www.dndbeyond.com/characters/{id}"));
    let upload = FileUploadBuilder::new("file").required(false).max_values(1);
    Form {
        id: format!("wm:c:load-{purpose}:{id}"),
        title: "D&D Beyond".into(),
        fields: vec![
            field(
                cx.t("Link zum Charakter", "Link to the character"),
                cx.t(
                    "Der Charakter muss auf D&D Beyond auf „Public“ stehen.",
                    "The character must be set to \"Public\" on D&D Beyond.",
                ),
                line("link", link.unwrap_or_default(), false, 200),
            ),
            field(
                cx.t("Oder JSON-Datei", "Or JSON file"),
                cx.t(
                    "Falls der Charakter privat bleiben soll.",
                    "If the character should stay private.",
                ),
                upload.build(),
            ),
        ],
    }
}

fn confirm_retire(cx: &Context, c: &Character) -> View {
    let question = cx.t(
        "wirklich in den Ruhestand schicken? Das lässt sich nicht rückgängig machen, und offene Anmeldungen enden. Gold und Gegenstände des Charakters sind danach nicht mehr nutzbar.",
        "should retire? This cannot be undone, and open applications end. Gold and items of the character can no longer be used.",
    );
    View::new(format!("**{}** {question}", c.name)).buttons(vec![
        button(
            format!("wm:c:retired:{}", c.id),
            cx.t("Ja, Ruhestand", "Yes, retire"),
            ButtonStyle::Danger,
        ),
        button(
            format!("wm:c:show:{}", c.id),
            cx.t("Nein", "No"),
            ButtonStyle::Secondary,
        ),
    ])
}

fn level_check(cx: &Context, id: u64) -> Result<Reply> {
    Ok(match cx.guild.check_level_up(&cx.actor, id)? {
        LevelCheck::Missing { missing, cost } => Reply::Say(
            cx.t(
                "Der nächste Aufstieg kostet {cost} XP. Es fehlen noch {missing} XP.",
                "The next level costs {cost} XP. {missing} XP are still missing.",
            )
            .replace("{cost}", &cost.to_string())
            .replace("{missing}", &missing.to_string()),
        ),
        LevelCheck::Possible(level_up) => {
            let text = cx
                .t(
                    "Du kannst für {cost} XP auf Level {level} aufsteigen. Abgebucht wird erst beim Abschluss.",
                    "You can reach level {level} for {cost} XP. The XP are charged only when you finish.",
                )
                .replace("{cost}", &level_up.cost.to_string())
                .replace("{level}", &level_up.target.to_string());
            Reply::Show(View::new(text).buttons(vec![
                button(
                    format!("wm:c:level-start:{id}"),
                    cx.t("Aufstieg beginnen", "Start level-up"),
                    ButtonStyle::Success,
                ),
                button(
                    format!("wm:c:show:{id}"),
                    cx.t("Zurück", "Back"),
                    ButtonStyle::Secondary,
                ),
            ]))
        }
    })
}

fn transfer_form(cx: &Context, id: u64) -> Result<Form> {
    let balance = cx.guild.account(cx.actor.user)?.dm_xp;
    Ok(Form {
        id: format!("wm:c:transferred:{id}"),
        title: cx.t("DM-XP übertragen", "Transfer DM XP").into(),
        fields: vec![field(
            cx.t("Menge", "Amount"),
            &format!("{}: {balance}", cx.t("Verfügbar", "Available")),
            line("amount", "", true, 7),
        )],
    })
}

fn history(cx: &Context, id: u64) -> Result<View> {
    // Reading the character first also checks that it belongs to the person.
    let character = cx.guild.own_character(&cx.actor, id)?;
    let mut text = format!(
        "**{}** · {}",
        character.name,
        cx.t("XP-Verlauf", "XP history")
    );
    for entry in cx.guild.history(id, 15)? {
        let reason = match entry.reason {
            Reason::QuestReward => cx.t("Quest", "quest"),
            Reason::LevelUp => cx.t("Aufstieg", "level-up"),
            Reason::DmTransfer => "DM-XP",
            Reason::Correction => cx.t("Korrektur", "correction"),
        };
        let (time, amount, balance) = (entry.time, entry.amount, entry.balance);
        text.push_str(&format!("\n<t:{time}:d> {amount:+} → {balance} · {reason}"));
        if !entry.note.is_empty() {
            text.push_str(&format!(" · {}", entry.note));
        }
    }
    Ok(View::new(text).buttons(vec![button(
        format!("wm:c:show:{id}"),
        cx.t("Zurück", "Back"),
        ButtonStyle::Secondary,
    )]))
}

/// Buttons and forms of moderators, `wm:m:<action>:<character or page>:<rest>`.
///
/// For decisions, the rest is the revision of the character in the report.
pub fn moderate(cx: &Context, action: &str, id: u64, rest: &str, input: &Input) -> Result<Reply> {
    // Buttons from before the revisions have none, which means the first.
    let revision = rest.parse().unwrap_or(0);
    let review = |decision| decide(cx, id, revision, decision, input.text("note")).map(Reply::Show);
    match action {
        "queue" => queue(cx).map(Reply::Show),
        "all" => all(cx, usize::try_from(id)?).map(Reply::Show),
        "pick" => report(cx, chosen(input)?).map(Reply::Show),
        "show" => report(cx, id).map(Reply::Show),
        "approve" => match linked_and_waiting(cx, id)? {
            Some(beyond) => {
                let purpose = Purpose::Approve { id, revision };
                Ok(Reply::Work(Work::Character(Source::Link(beyond), purpose)))
            }
            None => review(Decision::Approve),
        },
        // After a hint, without loading and comparing again.
        "approve-anyway" => review(Decision::Approve),
        "changes" => review(Decision::RequestChanges),
        "reject" => review(Decision::Reject),
        "ask-changes" => Ok(Reply::Ask(reason_form(cx, "changes", id, rest))),
        "ask-reject" => Ok(Reply::Ask(reason_form(cx, "reject", id, rest))),
        "ask-xp" => Ok(Reply::Ask(xp_form(cx, id))),
        "xp" => {
            let (amount, note) = (input.number("amount")?, input.text("note"));
            cx.guild.correct_xp(&cx.actor, id, amount, note)?;
            report(cx, id).map(Reply::Show)
        }
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

fn decide(cx: &Context, id: u64, revision: u32, decision: Decision, note: &str) -> Result<View> {
    let review = cx
        .guild
        .review_character(&cx.actor, id, revision, decision, note)?;
    match review {
        Review::Decided(_) => queue(cx),
        Review::Changed { seen, now } => Ok(changed(cx, id, seen.as_ref(), &now)),
    }
}

/// Number on D&D Beyond of a character that waits for a decision.
fn linked_and_waiting(cx: &Context, id: u64) -> Result<Option<u64>> {
    let waiting = cx.guild.review_queue(&cx.actor)?;
    Ok(waiting
        .iter()
        .find(|c| c.id == id)
        .and_then(|c| c.beyond_id))
}

/// Approve, unless the sheet on D&D Beyond is not the submitted one anymore.
fn approve_loaded(cx: &Context, id: u64, revision: u32, sheet: Result<Sheet>) -> Result<View> {
    let Ok(sheet) = sheet else {
        let text = cx.t(
            "⚠️ Der Charakter ließ sich nicht noch einmal von D&D Beyond laden, zum Beispiel weil er dort nicht auf „Public“ steht. Ob er seit dem Einreichen geändert wurde, ist deshalb unbekannt. Noch ist nichts freigegeben.",
            "⚠️ The character could not be loaded from D&D Beyond again, for example because it is not set to \"Public\" there. So it is unknown whether it was changed since it was submitted. Nothing is approved yet.",
        );
        return Ok(approve_anyway(cx, id, revision, text.into()));
    };
    match cx.guild.compare_sheet(&cx.actor, id, revision, sheet)? {
        Some((submitted, now)) => Ok(changed(cx, id, Some(&submitted), &now)),
        None => decide(cx, id, revision, Decision::Approve, ""),
    }
}

/// Tells the moderator what the player has changed since submitting.
fn changed(cx: &Context, id: u64, seen: Option<&Version>, now: &Version) -> View {
    let mut text = format!(
        "⚠️ **{}** {}",
        now.name,
        cx.t(
            "wurde seit dem Einreichen verändert. Noch ist nichts freigegeben.",
            "was changed since it was submitted. Nothing is approved yet.",
        )
    );
    if let Some(seen) = seen {
        text.push_str(&differences(cx, seen, now));
    }
    approve_anyway(cx, id, now.revision, text)
}

/// A hint, not a lock.
fn approve_anyway(cx: &Context, id: u64, revision: u32, text: String) -> View {
    View::new(text).buttons(vec![
        button(
            format!("wm:m:approve-anyway:{id}:{revision}"),
            cx.t("Trotzdem freigeben", "Approve anyway"),
            ButtonStyle::Success,
        ),
        button(
            format!("wm:m:show:{id}"),
            cx.t("Bericht ansehen", "Look at the report"),
            ButtonStyle::Primary,
        ),
    ])
}

/// One line for every difference between two versions.
fn differences(cx: &Context, old: &Version, new: &Version) -> String {
    let mut text = String::new();
    if old.name != new.name {
        text.push_str(&format!("\nName: {} → {}", old.name, new.name));
    }
    if old.level != new.level {
        text.push_str(&format!("\nLevel: {} → {}", old.level, new.level));
    }
    if old.classes != new.classes {
        let label = cx.t("Klassen", "Classes");
        text.push_str(&format!("\n{label}: {} → {}", old.classes, new.classes));
    }
    if old.beyond_id != new.beyond_id {
        text.push_str(cx.t(
            "\nEin anderer Charakter von D&D Beyond",
            "\nA different character from D&D Beyond",
        ));
    }
    for entry in new.entries_missing_in(old) {
        text.push_str(&format!("\n➕ {}", entry_line(cx, entry)));
    }
    for entry in old.entries_missing_in(new) {
        text.push_str(&format!("\n➖ {}", entry_line(cx, entry)));
    }
    text
}

/// An entry with the opinion of the lists of the administrator.
fn entry_line(cx: &Context, entry: &Entry) -> String {
    matched_entry_line(cx, entry, entry.list_match(&cx.settings))
}

fn matched_entry_line(cx: &Context, entry: &Entry, matched: ListMatch) -> String {
    let sign = match matched.verdict() {
        Verdict::Blocked => "⛔",
        Verdict::Unknown => "❔",
        Verdict::Allowed => "✅",
    };
    let homebrew = if entry.homebrew { " · Homebrew" } else { "" };
    let kind = entry.kind.name(cx.lang());
    let reason = matched.explanation(cx.lang());
    format!("{sign} {kind}: {}{homebrew} — {reason}", entry.name)
}

/// Every imported entry is listed, including class/species features that
/// were formerly hidden. The same full text is shown by the web adapter and
/// attached by the Discord adapter if it exceeds the message limit.
fn content_report(cx: &Context, contents: Vec<Entry>) -> String {
    if contents.is_empty() {
        return cx
            .t(
                "\n\nKeine importierten Inhalte zum Prüfen vorhanden.",
                "\n\nNo imported contents available to check.",
            )
            .into();
    }

    let mut entries: Vec<_> = contents
        .into_iter()
        .map(|entry| {
            let matched = entry.list_match(&cx.settings);
            (entry, matched)
        })
        .collect();
    let priority = |matched: ListMatch| match matched.verdict() {
        Verdict::Blocked => 0,
        Verdict::Unknown => 1,
        Verdict::Allowed => 2,
    };
    entries.sort_by_key(|(_, matched)| priority(*matched));
    let mut counts = [0; 3];
    for (_, matched) in &entries {
        counts[priority(*matched)] += 1;
    }
    let heading = cx.t(
        "**Inhalte** — aktueller Listenabgleich, keine vollständige Regelprüfung",
        "**Contents** — current list check, not a complete rules validation",
    );
    let (blocked, unknown, allowed) = (
        cx.t("gesperrt", "blocked"),
        cx.t("auf keiner Liste", "on no list"),
        cx.t("erlaubt", "allowed"),
    );
    let mut text = format!(
        "\n\n{heading}\n⛔ {} {blocked} · ❔ {} {unknown} · ✅ {} {allowed}",
        counts[0], counts[1], counts[2]
    );
    for (entry, matched) in entries {
        text.push_str(&format!("\n{}", matched_entry_line(cx, &entry, matched)));
    }
    text
}

fn queue(cx: &Context) -> Result<View> {
    let waiting = cx.guild.review_queue(&cx.actor)?;
    let title = cx.t("**Wartende Charaktere**", "**Waiting characters**");
    let mut view = View::new(format!("{title}: {}", waiting.len()));
    // More than fit are reached by working through the oldest ones.
    let shown = &waiting[..waiting.len().min(super::ui::MAX_ENTRIES)];
    if let Some(menu) = character_menu(cx, "wm:m:pick:0", shown) {
        view = view.row(menu);
    }
    Ok(view.buttons(vec![
        button(
            "wm:m:all:0",
            cx.t("Alle Charaktere", "All characters"),
            ButtonStyle::Secondary,
        ),
        home_button(cx),
    ]))
}

fn all(cx: &Context, page: usize) -> Result<View> {
    let mut characters = cx.guild.all_characters(&cx.actor)?;
    characters.sort_by_cached_key(|c| c.name.to_lowercase());
    let title = cx.t("**Alle Charaktere**", "**All characters**");
    let mut view = View::new(format!("{title}: {}", characters.len()));
    let (shown, mut buttons) = cx.page(&characters, page, |page| format!("wm:m:all:{page}"));
    if let Some(menu) = character_menu(cx, "wm:m:pick:0", shown) {
        view = view.row(menu);
    }
    buttons.push(button(
        "wm:m:queue:0",
        cx.t("Zurück", "Back"),
        ButtonStyle::Secondary,
    ));
    Ok(view.buttons(buttons))
}

/// Page of one character for moderators, with every imported entry.
fn report(cx: &Context, id: u64) -> Result<View> {
    let characters = cx.guild.all_characters(&cx.actor)?;
    let Some(c) = characters.iter().find(|c| c.id == id) else {
        return Ok(View::new(cx.t("Nicht gefunden.", "Not found.")));
    };
    let mut text = format!("<@{}>\n{}", c.owner, description(cx, c)?);
    // Only a hint, because moderators decide.
    let is_same = |other: &&Character| {
        c.beyond_id.is_some()
            && other.beyond_id == c.beyond_id
            && other.id != id
            && other.status != CharacterStatus::Retired
    };
    for other in characters.iter().filter(is_same) {
        let hint = cx.t(
            "Derselbe Charakter von D&D Beyond ist auch angemeldet von",
            "The same character from D&D Beyond is also registered by",
        );
        text.push_str(&format!("\n⚠️ {hint} <@{}>.", other.owner));
    }
    text.push_str(&content_report(cx, cx.guild.contents(&cx.actor, id)?));

    let mut buttons = Vec::new();
    let mut add = |action: &str, de, en, style| {
        let id = format!("wm:m:{action}:{id}:{}", c.revision);
        buttons.push(button(id, cx.t(de, en), style));
    };
    let may_review = cx.may(Right::ReviewCharacters);
    if may_review && c.status == CharacterStatus::Pending {
        add("approve", "Freigeben", "Approve", ButtonStyle::Success);
        add(
            "ask-changes",
            "Änderungen verlangen",
            "Request changes",
            ButtonStyle::Primary,
        );
        add("ask-reject", "Ablehnen", "Reject", ButtonStyle::Danger);
    }
    if may_review {
        add(
            "ask-xp",
            "XP korrigieren",
            "Correct XP",
            ButtonStyle::Secondary,
        );
    }
    if cx.settings.has(Feature::Economy) && cx.may(Right::CorrectAccounts) {
        buttons.push(button(
            format!("wm:e:ask-correct:{id}"),
            cx.t("Guthaben korrigieren", "Correct goods"),
            ButtonStyle::Secondary,
        ));
    }
    buttons.push(button(
        "wm:m:queue:0",
        cx.t("Zurück", "Back"),
        ButtonStyle::Secondary,
    ));
    Ok(View::new(text).buttons(buttons))
}

fn reason_form(cx: &Context, action: &str, id: u64, revision: &str) -> Form {
    let title = if action == "reject" {
        cx.t("Charakter ablehnen", "Reject character")
    } else {
        cx.t("Änderungen verlangen", "Request changes")
    };
    Form {
        id: format!("wm:m:{action}:{id}:{revision}"),
        title: title.into(),
        fields: vec![field(
            cx.t("Begründung für den Spieler", "Reason for the player"),
            "",
            paragraph("note", "", true, 500),
        )],
    }
}

fn xp_form(cx: &Context, id: u64) -> Form {
    Form {
        id: format!("wm:m:xp:{id}"),
        title: cx.t("XP korrigieren", "Correct XP").into(),
        fields: vec![
            note(cx.t(
                "Die Korrektur steht mit Begründung im Verlauf des Charakters.",
                "The correction and its reason appear in the history of the character.",
            )),
            field(
                cx.t("Betrag", "Amount"),
                cx.t(
                    "Zum Abziehen mit Minus, z. B. -5",
                    "Use a minus to subtract, e.g. -5",
                ),
                line("amount", "", true, 8),
            ),
            field(
                cx.t("Begründung", "Reason"),
                "",
                line("note", "", true, 200),
            ),
        ],
    }
}
