//! Pages and the public post for quests.
use super::{
    boundaries,
    characters::{chosen, home_button, unknown},
    economy::paid_text,
    ui::{
        button, field, format_hours, line, menu, multi_menu, note, option, paragraph, parse_hours,
        parse_number, parse_range, Context, Form, Input, Reply, View, MAX_ENTRIES,
    },
};
use anyhow::Result;
use twilight_model::channel::message::component::{ButtonStyle, Component};
use westmarch_core::{
    config::Language,
    quests::{Quest, QuestInfo, QuestStatus},
    settings::{Difficulty, Feature, Right, Settings},
};

const DIFFICULTIES: [Difficulty; 4] = [
    Difficulty::Easy,
    Difficulty::Normal,
    Difficulty::Hard,
    Difficulty::Deadly,
];

/// Buttons and forms, `wm:q:<action>:<quest>`.
pub fn handle(cx: &Context, action: &str, id: u64, input: &Input) -> Result<Reply> {
    let (guild, actor) = (cx.guild, &cx.actor);
    let page = |quest: Quest| Ok(Reply::Show(details(cx, &quest)?));
    match action {
        "list" => list(cx).map(Reply::Show),
        "pick" => page(guild.quest(actor, chosen(input)?)?),
        "show" => page(guild.quest(actor, id)?),
        "boundaries" => boundaries::quest_page(cx, id).map(Reply::Show),
        "boundaries-account" | "boundaries-character" => {
            boundaries::quest_profile(cx, id, action == "boundaries-account", input)
                .map(Reply::Show)
        }
        "hidden" => hidden_warnings(cx, id).map(Reply::Say),
        "apply" => application_form(cx, id),
        "applied" => {
            let character = parse_number(input.text("character"))?;
            let quest = guild.apply(actor, id, character, input.text("note"))?;
            Ok(Reply::Say(applied(cx, &quest)))
        }
        "leave" => {
            guild.withdraw(actor, id)?;
            let text = cx.t("Du bist abgemeldet.", "You have withdrawn.");
            Ok(Reply::Say(text.into()))
        }
        "new" => Ok(Reply::Ask(main_form(cx, None)?)),
        "create" => {
            let mut info = new_info(&cx.settings);
            read_main_form(&cx.settings, &mut info, input)?;
            page(guild.create_quest(actor, info)?)
        }
        "edit" => Ok(Reply::Ask(main_form(cx, Some(&guild.quest(actor, id)?))?)),
        "save" => page(guild.edit_quest(actor, id, |settings, info| {
            read_main_form(settings, info, input)
        })?),
        "more" => Ok(Reply::Ask(more_form(cx, &guild.quest(actor, id)?)?)),
        "save-more" => page(guild.edit_quest(actor, id, |settings, info| {
            read_more_form(settings, info, input)
        })?),
        "publish" => page(guild.publish_quest(actor, id)?),
        "players" => players(cx, id).map(Reply::Show),
        "select" => {
            let users: Result<Vec<u64>> = input.values.iter().map(|v| parse_number(v)).collect();
            guild.select_players(actor, id, &users?)?;
            players(cx, id).map(Reply::Show)
        }
        "start" => page(guild.start_quest(actor, id)?),
        "finish" => Ok(Reply::Ask(finish_form(cx, id)?)),
        "finished" => {
            let minutes = parse_hours(input.text("hours"))?;
            let present = input.choices("present").iter().map(|v| parse_number(v));
            let present: Result<Vec<u64>> = present.collect();
            page(guild.complete_quest(actor, id, minutes, &present?)?)
        }
        "cancel" => Ok(Reply::Show(confirm_cancel(cx, &guild.quest(actor, id)?))),
        "cancelled" => page(guild.cancel_quest(actor, id)?),
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

fn difficulty_name(difficulty: Difficulty, lang: Language) -> &'static str {
    match difficulty {
        Difficulty::Easy => lang.text("Leicht", "Easy"),
        Difficulty::Normal => lang.text("Normal", "Normal"),
        Difficulty::Hard => lang.text("Schwer", "Hard"),
        Difficulty::Deadly => lang.text("Tödlich", "Deadly"),
    }
}

fn status_name(status: QuestStatus, lang: Language) -> &'static str {
    match status {
        QuestStatus::Draft => lang.text("📝 Entwurf", "📝 Draft"),
        QuestStatus::Open => lang.text("📣 Anmeldung", "📣 Applications"),
        QuestStatus::Running => lang.text("⚔️ Läuft", "⚔️ Running"),
        QuestStatus::Completed => lang.text("🏁 Abgeschlossen", "🏁 Completed"),
        QuestStatus::Cancelled => lang.text("❌ Abgesagt", "❌ Cancelled"),
    }
}

/// `3-5`, `ab 3`, `bis 5`, or `None` without limits.
fn level_text(info: &QuestInfo, settings: &Settings) -> Option<String> {
    let lang = settings.language;
    match info.limits(settings) {
        (Some(min), Some(max)) if min == max => Some(min.to_string()),
        (Some(min), Some(max)) => Some(format!("{min}-{max}")),
        (Some(min), None) => Some(format!("{} {min}", lang.text("ab", "from"))),
        (None, Some(max)) => Some(format!("{} {max}", lang.text("bis", "up to"))),
        (None, None) => None,
    }
}

/// NOTE: This text is public. Never add personal notes, protected warnings
/// (only that they exist), or who was not chosen.
fn public_text(quest: &Quest, settings: &Settings) -> String {
    let lang = settings.language;
    let info = &quest.info;
    let mut text = format!(
        "## {}\n{} · DM <@{}>\n\n{}\n",
        info.title,
        status_name(quest.status, lang),
        quest.dm,
        info.description
    );
    let mut add = |de, en, value: String| {
        text.push_str(&format!("\n**{}:** {value}", lang.text(de, en)));
    };
    let (start, end) = (info.start, info.deadline());
    let campaign = quest.campaign.as_ref();
    let on = settings.has(Feature::Campaigns);
    if let Some(campaign) = campaign.filter(|_| on) {
        add("Kampagne", "Campaign", campaign.title.clone());
    }
    add("Beginn", "Start", format!("<t:{start}:f> (<t:{start}:R>)"));
    if quest.status == QuestStatus::Open && end != start {
        add("Anmeldung bis", "Apply until", format!("<t:{end}:f>"));
    }
    add(
        "Dauer",
        "Duration",
        format!("{} h", format_hours(info.minutes, lang)),
    );
    if let Some(levels) = level_text(info, settings) {
        add("Level", "Level", levels);
    }
    add(
        "Schwierigkeit",
        "Difficulty",
        difficulty_name(info.difficulty, lang).into(),
    );
    let min = quest.needed_players(settings);
    let places = format!("{}/{} (min. {min})", quest.selected(), info.max_players);
    add("Plätze", "Places", places);
    if quest.status == QuestStatus::Open {
        let waiting = quest.applications.len() - quest.selected();
        add(
            "Weitere Anmeldungen",
            "Other applications",
            waiting.to_string(),
        );
    }
    if !info.warnings.is_empty() {
        add(
            "Inhaltswarnungen",
            "Content warnings",
            info.warnings.clone(),
        );
    }
    let selected = quest.applications.iter().filter(|a| a.selected);
    let mentions: Vec<_> = selected.map(|a| format!("<@{}>", a.user)).collect();
    if !mentions.is_empty() {
        add("Dabei", "Taking part", mentions.join(" "));
    }
    text
}

fn player_buttons(quest: &Quest, lang: Language) -> Vec<Component> {
    let mut buttons = Vec::new();
    let mut add = |action: &str, de, en, style| {
        let id = format!("wm:q:{action}:{}", quest.id);
        buttons.push(button(id, lang.text(de, en), style));
    };
    if quest.status == QuestStatus::Open {
        add("apply", "Anmelden", "Apply", ButtonStyle::Success);
        add("leave", "Abmelden", "Withdraw", ButtonStyle::Secondary);
    }
    if !quest.info.hidden_warnings.is_empty() {
        add(
            "hidden",
            "Geschützte Hinweise",
            "Protected warnings",
            ButtonStyle::Secondary,
        );
    }
    buttons
}

/// The post everyone sees in the quest channel.
pub fn public_post(quest: &Quest, settings: &Settings) -> View {
    let mut buttons = player_buttons(quest, settings.language);
    if matches!(quest.status, QuestStatus::Open | QuestStatus::Running) {
        buttons.push(button(
            format!("wm:q:show:{}", quest.id),
            settings.language.text("Details", "Details"),
            ButtonStyle::Secondary,
        ));
    }
    View::new(public_text(quest, settings)).buttons(buttons)
}

fn list(cx: &Context) -> Result<View> {
    let quests = cx.guild.quests(&cx.actor)?;
    let mut view = View::new(cx.t("**Quests**", "**Quests**"));
    if quests.is_empty() {
        view.text.push_str(cx.t(
            "\nZurzeit gibt es keine Quests.",
            "\nThere are no quests at the moment.",
        ));
    }
    let mut options = Vec::new();
    // Sorted by start, so later quests move up when earlier ones have ended.
    for quest in quests.iter().take(MAX_ENTRIES) {
        let (title, start) = (&quest.info.title, quest.info.start);
        let status = status_name(quest.status, cx.lang());
        view.text
            .push_str(&format!("\n• <t:{start}:f> · {title} · {status}"));
        let about = format!("{status} · {}/{}", quest.selected(), quest.info.max_players);
        options.push(option(title, &about, quest.id.to_string()));
    }
    if !options.is_empty() {
        let placeholder = cx.t("Quest öffnen …", "Open a quest …");
        view = view.row(menu("wm:q:pick:0", placeholder, options));
    }
    let mut buttons = Vec::new();
    if cx.may(Right::OfferQuests) {
        buttons.push(button(
            "wm:q:new:0",
            cx.t("Quest ausschreiben", "Offer a quest"),
            ButtonStyle::Primary,
        ));
    }
    buttons.push(home_button(cx));
    Ok(view.buttons(buttons))
}

/// Private page: the public text plus what this person can do.
pub fn details(cx: &Context, quest: &Quest) -> Result<View> {
    let mut text = public_text(quest, &cx.settings);
    if let Some(own) = quest.application(cx.actor.user) {
        text.push_str(match (quest.status, own.selected) {
            (QuestStatus::Open, false) => cx.t("\n\nDu bist angemeldet.", "\n\nYou have applied."),
            (QuestStatus::Open | QuestStatus::Running, true) => {
                cx.t("\n\nDu bist dabei!", "\n\nYou have a place!")
            }
            _ => "",
        });
    }
    if let Some(result) = &quest.result {
        text.push_str(&format!(
            "\n\n{}: {} h · {} XP · DM {} XP",
            cx.t("Ergebnis", "Result"),
            format_hours(result.minutes, cx.lang()),
            result.player_xp,
            result.dm_xp
        ));
        text.push_str(&paid_text(cx, &result.currencies)?);
    }

    let mut buttons = Vec::new();
    let mut add = |action: &str, de, en, style| {
        buttons.push(button(
            format!("wm:q:{action}:{}", quest.id),
            cx.t(de, en),
            style,
        ));
    };
    if quest.is_managed_by(&cx.actor, &cx.settings) {
        use ButtonStyle::{Danger, Primary, Secondary, Success};
        if quest.dm == cx.actor.user
            && matches!(quest.status, QuestStatus::Open | QuestStatus::Running)
        {
            add(
                "boundaries",
                "Spielgrenzen (privat)",
                "Safety boundaries (private)",
                Secondary,
            );
        }
        match quest.status {
            QuestStatus::Draft => {
                add("publish", "Veröffentlichen", "Publish", Success);
                add("edit", "Bearbeiten", "Edit", Primary);
                add(
                    "more",
                    "Level, Frist, Warnungen",
                    "Levels, deadline, warnings",
                    Primary,
                );
                add("cancel", "Verwerfen", "Discard", Danger);
            }
            QuestStatus::Open => {
                add("players", "Teilnehmer wählen", "Choose players", Primary);
                add("start", "Quest beginnen", "Start quest", Success);
                add("edit", "Bearbeiten", "Edit", Secondary);
                add(
                    "more",
                    "Level, Frist, Warnungen",
                    "Levels, deadline, warnings",
                    Secondary,
                );
                add("cancel", "Absagen", "Cancel quest", Danger);
            }
            QuestStatus::Running => {
                add("finish", "Abschließen", "Complete", Success);
                add("cancel", "Absagen", "Cancel quest", Danger);
            }
            _ => {}
        }
    }
    let mut navigation = player_buttons(quest, cx.lang());
    if cx.settings.has(Feature::Campaigns) {
        let mut add = |id: String, de, en| {
            navigation.push(button(id, cx.t(de, en), ButtonStyle::Secondary));
        };
        if let Some(campaign) = &quest.campaign {
            let id = format!("wm:k:show:{}", campaign.id);
            add(id, "Zur Kampagne", "Open campaign");
        }
        let ended = matches!(
            quest.status,
            QuestStatus::Completed | QuestStatus::Cancelled
        );
        if quest.is_managed_by(&cx.actor, &cx.settings) && !ended {
            let id = format!("wm:k:choose:{}", quest.id);
            add(id, "Kampagne wählen", "Choose campaign");
        }
    }
    navigation.push(button(
        "wm:q:list:0",
        cx.t("Alle Quests", "All quests"),
        ButtonStyle::Secondary,
    ));
    Ok(View::new(text).buttons(buttons).buttons(navigation))
}

fn hidden_warnings(cx: &Context, id: u64) -> Result<String> {
    let quest = cx.guild.quest(&cx.actor, id)?;
    Ok(format!(
        "**{}**\n||{}||",
        cx.t("Geschützte Inhaltswarnungen", "Protected content warnings"),
        quest.info.hidden_warnings
    ))
}

/// Shows eligible characters as choices and the others with the reason.
fn application_form(cx: &Context, id: u64) -> Result<Reply> {
    let quest = cx.guild.quest(&cx.actor, id)?;
    let current = quest.application(cx.actor.user);
    let (mut options, mut reasons) = (Vec::new(), String::new());
    for character in cx.guild.own_characters(&cx.actor)? {
        match quest.info.check_character(&cx.settings, &character) {
            Ok(()) => {
                let about = format!("Level {} · {}", character.level, character.classes);
                let mut option = option(&character.name, &about, character.id.to_string());
                option.default = current.is_some_and(|a| a.character == character.id);
                options.push(option);
            }
            Err(reason) => {
                let reason = cx.t(&reason.de, &reason.en);
                reasons.push_str(&format!("\n• {}: {reason}", character.name));
            }
        }
    }
    if options.is_empty() {
        let text = cx.t(
            "Du hast keinen passenden Charakter für diese Quest.",
            "You have no suitable character for this quest.",
        );
        return Ok(Reply::Say(format!("{text}{reasons}")));
    }
    let placeholder = cx.t("Charakter wählen", "Choose a character");
    let mut fields = vec![
        field(
            cx.t("Charakter", "Character"),
            "",
            menu("character", placeholder, options),
        ),
        field(
            cx.t(
                "Persönliche Grenzen (freiwillig)",
                "Personal boundaries (optional)",
            ),
            cx.t(
                "Sieht nur der DM. Wird nach der Quest gelöscht.",
                "Only the DM can see this. Deleted after the quest.",
            ),
            paragraph(
                "note",
                current.map(|a| a.note.clone()).unwrap_or_default(),
                false,
                300,
            ),
        ),
    ];
    if !reasons.is_empty() {
        let title = cx.t("**Nicht möglich:**", "**Not possible:**");
        fields.push(note(format!("{title}{reasons}")));
    }
    Ok(Reply::Ask(Form {
        id: format!("wm:q:applied:{id}"),
        title: cx.t("Für die Quest anmelden", "Apply for the quest").into(),
        fields,
    }))
}

fn applied(cx: &Context, quest: &Quest) -> String {
    let title = &quest.info.title;
    let next = if cx.settings.auto_select {
        cx.t(
            "Die Plätze werden zum Anmeldeschluss nach Reihenfolge vergeben.",
            "Places are given in order of application at the deadline.",
        )
    } else {
        cx.t(
            "Der DM wählt die Teilnehmer aus; du bekommst eine Nachricht.",
            "The DM chooses the participants; you will get a message.",
        )
    };
    format!(
        "{} „{title}“. {next}",
        cx.t("Du bist angemeldet für", "You have applied for")
    )
}

fn new_info(settings: &Settings) -> QuestInfo {
    QuestInfo {
        title: String::new(),
        description: String::new(),
        start: 0,
        deadline: None,
        minutes: 180,
        min_players: settings.min_players.max(3),
        max_players: settings.min_players.max(5),
        min_level: None,
        max_level: None,
        difficulty: Difficulty::Normal,
        warnings: String::new(),
        hidden_warnings: String::new(),
    }
}

fn main_form(cx: &Context, quest: Option<&Quest>) -> Result<Form> {
    let info = quest.map_or_else(|| new_info(&cx.settings), |q| q.info.clone());
    let start = match quest {
        Some(_) => cx.settings.format_time(info.start)?,
        None => String::new(),
    };
    let id = quest.map_or("wm:q:create:0".into(), |q| format!("wm:q:save:{}", q.id));
    let zone = &cx.settings.time_zone;
    Ok(Form {
        id,
        title: "Quest".into(),
        fields: vec![
            field(
                cx.t("Titel", "Title"),
                "",
                line("title", info.title, true, 80),
            ),
            field(
                cx.t("Beschreibung", "Description"),
                "",
                paragraph("description", info.description, true, 1000),
            ),
            field(
                cx.t("Beginn", "Start"),
                &format!(
                    "{} ({zone})",
                    cx.t("Beispiel: 31.01.2027 19:30", "Example: 2027-01-31 19:30")
                ),
                line("start", start, true, 20),
            ),
            field(
                cx.t("Dauer in Stunden", "Duration in hours"),
                "",
                line("hours", format_hours(info.minutes, cx.lang()), true, 6),
            ),
            field(
                cx.t("Spielerzahl", "Number of players"),
                cx.t(
                    "Mindestens-höchstens, ohne DM",
                    "Minimum-maximum, without the DM",
                ),
                line(
                    "players",
                    format!("{}-{}", info.min_players, info.max_players),
                    true,
                    7,
                ),
            ),
        ],
    })
}

fn read_main_form(settings: &Settings, info: &mut QuestInfo, input: &Input) -> Result<()> {
    info.title = input.text("title").into();
    info.description = input.text("description").into();
    info.start = settings.parse_time(input.text("start"))?;
    info.minutes = parse_hours(input.text("hours"))?;
    (info.min_players, info.max_players) = parse_range(input.text("players"))?;
    Ok(())
}

fn more_form(cx: &Context, quest: &Quest) -> Result<Form> {
    let info = &quest.info;
    let levels = match (info.min_level, info.max_level) {
        (None, None) => String::new(),
        (min, max) => {
            let text = |level: Option<u8>| level.map(|l| l.to_string()).unwrap_or_default();
            format!("{}-{}", text(min), text(max))
        }
    };
    let deadline = info.deadline.map(|t| cx.settings.format_time(t));
    let difficulties = DIFFICULTIES.iter().map(|d| {
        let mut option = option(difficulty_name(*d, cx.lang()), "", difficulty_id(*d));
        option.default = *d == info.difficulty;
        option
    });
    // Tell the DM if an entered limit has no effect at the moment.
    let checks = match (cx.settings.check_min_level, cx.settings.check_max_level) {
        (true, true) => cx.t("Beispiele: 3-5, 3-, -5", "Examples: 3-5, 3-, -5"),
        (true, false) => cx.t(
            "Beispiel: 3- (Höchstlevel wird nicht geprüft)",
            "Example: 3- (maximum is not checked)",
        ),
        (false, true) => cx.t(
            "Beispiel: -5 (Mindestlevel wird nicht geprüft)",
            "Example: -5 (minimum is not checked)",
        ),
        (false, false) => cx.t(
            "Levelprüfung ist auf diesem Server ausgeschaltet",
            "Level checks are off on this server",
        ),
    };
    Ok(Form {
        id: format!("wm:q:save-more:{}", quest.id),
        title: cx
            .t("Level, Frist, Warnungen", "Levels, deadline, warnings")
            .into(),
        fields: vec![
            field(
                cx.t("Levelbereich", "Level range"),
                checks,
                line("levels", levels, false, 7),
            ),
            field(
                cx.t("Schwierigkeit", "Difficulty"),
                "",
                menu("difficulty", "…", difficulties.collect()),
            ),
            field(
                cx.t("Anmeldeschluss", "Application deadline"),
                cx.t("Leer: bis zum Beginn", "Empty: until the start"),
                line(
                    "deadline",
                    deadline.transpose()?.unwrap_or_default(),
                    false,
                    20,
                ),
            ),
            field(
                cx.t("Inhaltswarnungen (öffentlich)", "Content warnings (public)"),
                "",
                paragraph("warnings", info.warnings.clone(), false, 300),
            ),
            field(
                cx.t("Geschützte Warnungen", "Protected warnings"),
                cx.t(
                    "Nur auf Knopfdruck sichtbar, z. B. wenn sie etwas verraten",
                    "Shown only on request, e.g. if they contain spoilers",
                ),
                paragraph("hidden", info.hidden_warnings.clone(), false, 300),
            ),
        ],
    })
}

/// Name of a difficulty in menus and settings.
pub fn difficulty_id(difficulty: Difficulty) -> &'static str {
    match difficulty {
        Difficulty::Easy => "easy",
        Difficulty::Normal => "normal",
        Difficulty::Hard => "hard",
        Difficulty::Deadly => "deadly",
    }
}

pub fn parse_difficulty(id: &str) -> Option<Difficulty> {
    DIFFICULTIES.into_iter().find(|d| difficulty_id(*d) == id)
}

/// `3-5`, `3-`, `-5`, `4` or nothing.
fn parse_levels(text: &str) -> Result<(Option<u8>, Option<u8>)> {
    let level = |text: &str| match text.trim() {
        "" => Ok(None),
        text => parse_number(text).map(Some),
    };
    match text.split_once(['-', '–']) {
        Some((min, max)) => Ok((level(min)?, level(max)?)),
        None => level(text).map(|level| (level, level)),
    }
}

fn read_more_form(settings: &Settings, info: &mut QuestInfo, input: &Input) -> Result<()> {
    (info.min_level, info.max_level) = parse_levels(input.text("levels"))?;
    if let Some(difficulty) = parse_difficulty(input.text("difficulty")) {
        info.difficulty = difficulty;
    }
    info.deadline = match input.text("deadline") {
        "" => None,
        text => Some(settings.parse_time(text)?),
    };
    info.warnings = input.text("warnings").into();
    info.hidden_warnings = input.text("hidden").into();
    Ok(())
}

/// Page for choosing participants, only for the DM.
fn players(cx: &Context, id: u64) -> Result<View> {
    let quest = cx.guild.quest(&cx.actor, id)?;
    let mut applicants = cx.guild.applicants(&cx.actor, id)?;
    // Selected players first, so that none of them is cut off from the menu.
    applicants.sort_by_key(|(application, _)| !application.selected);
    let mut text = format!(
        "**{}** · {}/{}",
        quest.info.title,
        quest.selected(),
        quest.info.max_players
    );
    let mut options = Vec::new();
    for (application, character) in &applicants {
        let sign = if application.selected { "✅" } else { "🕓" };
        let (user, name, level) = (application.user, &character.name, character.level);
        text.push_str(&format!("\n{sign} <@{user}> · {name} · Level {level}"));
        if !application.note.is_empty() {
            text.push_str(&format!("\n> {}", application.note.replace('\n', "\n> ")));
        }
        if options.len() < MAX_ENTRIES {
            let about = format!("Level {level} · {}", character.classes);
            let mut option = option(name, &about, user.to_string());
            option.default = application.selected;
            options.push(option);
        }
    }
    let mut view = View::new(text);
    if options.is_empty() {
        view.text
            .push_str(cx.t("\nNoch keine Anmeldungen.", "\nNo applications yet."));
    } else {
        let max = quest.info.max_players as usize;
        let placeholder = cx.t("Teilnehmer auswählen", "Choose participants");
        view = view.row(multi_menu(
            &format!("wm:q:select:{id}"),
            placeholder,
            options,
            max,
        ));
    }
    let mut buttons = vec![button(
        format!("wm:q:show:{id}"),
        cx.t("Zurück", "Back"),
        ButtonStyle::Secondary,
    )];
    if quest.dm == cx.actor.user && matches!(quest.status, QuestStatus::Open | QuestStatus::Running)
    {
        buttons.push(button(
            format!("wm:q:boundaries:{id}"),
            cx.t("Spielgrenzen (privat)", "Safety boundaries (private)"),
            ButtonStyle::Secondary,
        ));
    }
    Ok(view.buttons(buttons))
}

fn finish_form(cx: &Context, id: u64) -> Result<Form> {
    let quest = cx.guild.quest(&cx.actor, id)?;
    let (settings, info) = (&cx.settings, &quest.info);
    let options: Vec<_> = cx
        .guild
        .applicants(&cx.actor, id)?
        .iter()
        .map(|(application, character)| {
            let mut option = option(&character.name, "", application.user.to_string());
            option.default = true;
            option
        })
        .collect();
    let reward = |reward| settings.reward(reward, info.difficulty, info.minutes);
    let preview = format!(
        "{} {} h: {} XP · DM {} XP",
        cx.t("Belohnung bei", "Reward for"),
        format_hours(info.minutes, cx.lang()),
        reward(settings.player_reward),
        reward(settings.dm_reward)
    );
    let max = options.len();
    let mut present = multi_menu("present", "…", options, max);
    present.min_values = Some(1);
    Ok(Form {
        id: format!("wm:q:finished:{id}"),
        title: cx.t("Quest abschließen", "Complete quest").into(),
        fields: vec![
            note(preview),
            field(
                cx.t("Tatsächliche Dauer in Stunden", "Actual duration in hours"),
                "",
                line("hours", format_hours(info.minutes, cx.lang()), true, 6),
            ),
            field(cx.t("Wer war dabei?", "Who took part?"), "", present),
        ],
    })
}

fn confirm_cancel(cx: &Context, quest: &Quest) -> View {
    let question = cx.t("wirklich absagen?", "should really be cancelled?");
    View::new(format!("**{}** {question}", quest.info.title)).buttons(vec![
        button(
            format!("wm:q:cancelled:{}", quest.id),
            cx.t("Ja, absagen", "Yes, cancel it"),
            ButtonStyle::Danger,
        ),
        button(
            format!("wm:q:show:{}", quest.id),
            cx.t("Nein", "No"),
            ButtonStyle::Secondary,
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_ranges_can_be_open() {
        assert_eq!(parse_levels("").unwrap(), (None, None));
        assert_eq!(parse_levels("3-5").unwrap(), (Some(3), Some(5)));
        assert_eq!(parse_levels("3 -").unwrap(), (Some(3), None));
        assert_eq!(parse_levels("-5").unwrap(), (None, Some(5)));
        assert_eq!(parse_levels("4").unwrap(), (Some(4), Some(4)));
        assert!(parse_levels("a-b").is_err());
    }
}
