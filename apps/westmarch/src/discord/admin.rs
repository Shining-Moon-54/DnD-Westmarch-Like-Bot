//! Settings pages for administrators.
use super::{
    ai, backups,
    characters::{home_button, unknown},
    quests::{difficulty_id, parse_difficulty},
    ui::{
        button, field, line, menu, multi_menu, option, paragraph, parse_number, server_menu,
        Context, Form, Input, Reply, View,
    },
};
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};
use twilight_model::{
    channel::{
        message::component::{ButtonStyle, SelectDefaultValue, SelectMenuType},
        ChannelType,
    },
    id::Id,
};
use westmarch_core::{
    guild::refusal,
    settings::{parse_domain, parse_portal, Difficulty, Feature, Right, Settings},
};

/// Roles that can share one right.
const MAX_ROLES: u8 = 10;

/// Buttons, menus and forms, `wm:s:<action>:0`.
pub fn handle(cx: &Context, action: &str, rest: &str, input: &Input) -> Result<Reply> {
    // NOTE: `configure` checks the permission before it calls `change`.
    let save = |change: &dyn Fn(&mut Settings) -> Result<()>| {
        let settings = cx.guild.configure(&cx.actor, |settings| change(settings))?;
        let cx = Context::new(cx.guild, settings, cx.actor.clone());
        Ok(Reply::Show(overview(&cx)))
    };
    let chosen_id = || input.values.first().map(|v| parse_number(v)).transpose();
    // Reading settings is harmless, but the pages are useless for others.
    if !cx.actor.admin {
        let text = cx.t(
            "Einstellungen dürfen nur Administratoren ändern.",
            "Only administrators can change settings.",
        );
        return Ok(Reply::Say(text.into()));
    }
    match action {
        "show" => Ok(Reply::Show(overview(cx))),
        "features" => save(&|s| {
            let chosen = |f: &Feature| input.values.iter().any(|v| v == f.id());
            s.features = Feature::OPTIONAL.into_iter().filter(chosen).collect();
            Ok(())
        }),
        "moderator" => save(&|s| {
            s.moderator_role = chosen_id()?;
            Ok(())
        }),
        "dm" => save(&|s| {
            s.dm_role = chosen_id()?;
            Ok(())
        }),
        "channel" => save(&|s| {
            s.quest_channel = chosen_id()?;
            Ok(())
        }),
        "ask-quests" => Ok(Reply::Ask(quest_form(cx))),
        "quests" => save(&|s| read_quest_form(s, input)),
        "ask-levels" => Ok(Reply::Ask(level_form(cx))),
        "levels" => {
            save(&|s| read_level_form(s, input))?;
            Ok(Reply::Show(level_table(cx)))
        }
        "table" => Ok(Reply::Show(level_table(cx))),
        "ask-rewards" => Ok(Reply::Ask(reward_form(cx))),
        "rewards" => save(&|s| read_reward_form(s, input)),
        "ask-contents" => Ok(Reply::Ask(content_form(cx))),
        "contents" => save(&|s| read_content_form(s, input)),
        "ask-website" => Ok(Reply::Ask(website_form(cx))),
        "website" => save(&|s| read_website_form(s, input)),
        "ask-ai" => Ok(Reply::Ask(ai::limit_form(cx))),
        "ai" => save(&|s| ai::read_limit_form(s, input)),
        "ask-backups" => Ok(Reply::Ask(backups::frequency_form(cx))),
        "backups" => save(&|s| backups::read_frequency_form(s, input)),
        "rights" => Ok(Reply::Show(rights(cx))),
        "right" | "right-roles" | "right-normal" | "right-admins" => {
            // The right is chosen in the menu or part of the button.
            let chosen = input.values.first().filter(|_| action == "right");
            let id = chosen.map_or(rest, String::as_str);
            let Some(right) = Right::ALL.into_iter().find(|r| r.id() == id) else {
                return Ok(Reply::Say(unknown(cx)));
            };
            let roles = match action {
                "right" => return Ok(Reply::Show(right_page(cx, right))),
                "right-normal" => None,
                "right-admins" => Some(BTreeSet::new()),
                _ => Some(
                    input
                        .values
                        .iter()
                        .map(|v| parse_number(v))
                        .collect::<Result<_>>()?,
                ),
            };
            save(&|s| {
                match roles.clone() {
                    Some(roles) => s.rights.insert(right, roles),
                    None => s.rights.remove(&right),
                };
                Ok(())
            })?;
            let cx = Context::new(cx.guild, cx.guild.settings(), cx.actor.clone());
            Ok(Reply::Show(right_page(&cx, right)))
        }
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

fn feature_name(cx: &Context, feature: Feature) -> (&'static str, &'static str) {
    let texts = match feature {
        Feature::Characters => [
            ("Charaktere und XP", "Characters and XP"),
            ("Anlegen, prüfen, aufsteigen", "Create, review, level up"),
        ],
        Feature::Quests => [
            ("Quests", "Quests"),
            (
                "Ausschreiben und anmelden; braucht Charaktere",
                "Offer and apply; needs characters",
            ),
        ],
        Feature::Rules => [
            ("Regelwerk", "Rules"),
            (
                "Serverregeln mit Versionen und Suche",
                "Server rules with versions and search",
            ),
        ],
        Feature::Economy => [
            ("Währungen und Konto", "Currencies and account"),
            (
                "Eigene Währungen und Umtausch; braucht Charaktere",
                "Own currencies and exchange; needs characters",
            ),
        ],
        Feature::Shop => [
            ("Shop und Inventar", "Shop and inventory"),
            (
                "Gegenstände und Angebote; braucht Währungen",
                "Items and offers; needs currencies",
            ),
        ],
        Feature::Campaigns => [
            ("Kampagnen", "Campaigns"),
            (
                "Gemeinsame Zeitlinie und Welt; braucht Quests",
                "Shared timeline and world; needs quests",
            ),
        ],
        Feature::Trade => [
            ("Handel", "Trading"),
            (
                "Tauschen zwischen Spielern; braucht den Shop",
                "Exchange between players; needs the shop",
            ),
        ],
        Feature::Auctions => [
            ("Auktionshaus", "Auction house"),
            (
                "Gegenstände versteigern; braucht den Shop",
                "Items for the highest bid; needs the shop",
            ),
        ],
        Feature::Crafting => [
            ("Herstellung", "Crafting"),
            (
                "Rezepte mit Zutaten und Dauer; braucht den Shop",
                "Recipes with ingredients and duration; needs the shop",
            ),
        ],
        Feature::Maps => [
            ("Karten", "Maps"),
            (
                "Zoombare Karten mit Markierungen und Nebel",
                "Zoomable maps with markers and fog",
            ),
        ],
        Feature::PlayerWebsite => [
            ("Webseite für Spieler", "Website for players"),
            (
                "Alles auch im Browser; Internet unter „Webseite“",
                "Everything in the browser too; internet: \"Website\"",
            ),
        ],
        Feature::Ai => [
            ("KI", "AI"),
            (
                "Fragen für alle, Befehle für Administratoren; kann kosten",
                "Questions for all, orders for administrators; may cost",
            ),
        ],
        Feature::UpdateHints => [
            ("Hinweis auf neue Versionen", "Hints about new versions"),
            (
                "Fragt täglich bei GitHub; installiert nichts",
                "Asks GitHub every day; installs nothing",
            ),
        ],
        Feature::Backups => [
            ("Automatische Sicherungen", "Automatic backups"),
            (
                "Zunächst täglich; mehr unter „Sicherungen“",
                "Daily at first; more under \"Backups\"",
            ),
        ],
    };
    let [name, about] = texts.map(|(de, en)| cx.lang().text(de, en));
    (name, about)
}

fn overview(cx: &Context) -> View {
    let s = &cx.settings;
    let features = Feature::OPTIONAL.map(|feature| {
        let (name, about) = feature_name(cx, feature);
        let mut option = option(name, about, feature.id());
        option.default = s.has(feature);
        option
    });
    let role = |role: Option<u64>| role.and_then(Id::new_checked).map(SelectDefaultValue::Role);
    let channel = s.quest_channel.and_then(Id::new_checked);
    let mut channel = server_menu(
        "wm:s:channel:0",
        cx.t("Kanal für Quest-Posts", "Channel for quest posts"),
        SelectMenuType::Channel,
        channel.map(SelectDefaultValue::Channel),
    );
    channel.channel_types = Some(vec![ChannelType::GuildText]);
    let form = |action: &str, de, en| {
        button(
            format!("wm:s:{action}:0"),
            cx.t(de, en),
            ButtonStyle::Secondary,
        )
    };
    View::new(cx.t(
        "**Einstellungen**\nCharaktere, Quests und Regeln sind immer an. Von oben nach unten: optionale Funktionen, Moderatorenrolle, DM-Rolle, Kanal für Quest-Posts. Im Kanal braucht der Bot die Rechte „Kanal ansehen“ und „Nachrichten senden“.",
        "**Settings**\nCharacters, quests and rules are always on. From top to bottom: optional features, moderator role, DM role, channel for quest posts. The bot needs the permissions \"View Channel\" and \"Send Messages\" there.",
    ))
    .row(multi_menu(
        "wm:s:features:0",
        cx.t("Optionale Funktionen", "Optional features"),
        features.into(),
        Feature::OPTIONAL.len(),
    ))
    .row(server_menu(
        "wm:s:moderator:0",
        cx.t("Moderatorenrolle", "Moderator role"),
        SelectMenuType::Role,
        role(s.moderator_role),
    ))
    .row(server_menu(
        "wm:s:dm:0",
        cx.t("DM-Rolle", "DM role"),
        SelectMenuType::Role,
        role(s.dm_role),
    ))
    .row(channel)
    .buttons(vec![
        form("ask-quests", "Questregeln", "Quest rules"),
        form("ask-levels", "Levelkosten", "Level costs"),
        form("ask-rewards", "Belohnungen", "Rewards"),
        form("ask-contents", "Inhalte und Forum", "Contents and forum"),
        home_button(cx),
    ])
}

/// Who has a right at the moment.
fn holders(cx: &Context, right: Right) -> String {
    let Some(roles) = cx.settings.rights.get(&right) else {
        let text = if right.is_for_dms() {
            cx.t("Moderatoren und DMs", "Moderators and DMs")
        } else {
            cx.t("Moderatoren", "Moderators")
        };
        return text.into();
    };
    if roles.is_empty() {
        return cx.t("nur Administratoren", "administrators only").into();
    }
    let roles: Vec<_> = roles.iter().map(|role| format!("<@&{role}>")).collect();
    roles.join(", ")
}

fn rights(cx: &Context) -> View {
    let mut text = cx
        .t(
            "**Rechte verteilen**\nAdministratoren dürfen immer alles. Einstellungen, Währungen, Module, Webseite und das Verteilen der Rechte bleiben immer bei ihnen.\n",
            "**Hand out rights**\nAdministrators can always do everything. Settings, currencies, modules, the website and handing out rights always stay with them.\n",
        )
        .to_owned();
    // Rights of features that are off would only confuse.
    let active = |right: &Right| cx.settings.has(right.feature());
    let mut options = Vec::new();
    for right in Right::ALL.into_iter().filter(active) {
        let name = right.text(cx.lang());
        text.push_str(&format!("\n• {name}: {}", holders(cx, right)));
        options.push(option(name, "", right.id()));
    }
    let label = cx.t("Recht ändern …", "Change a right …");
    View::new(text)
        .row(menu("wm:s:right:0", label, options))
        .buttons(vec![home_button(cx)])
}

fn right_page(cx: &Context, right: Right) -> View {
    let id = right.id();
    let text = format!(
        "**{}**\n{}: {}\n\n{}",
        right.text(cx.lang()),
        cx.t("Zurzeit", "Currently"),
        holders(cx, right),
        cx.t(
            "Ausgewählte Rollen ersetzen die üblichen. Sollen Moderatoren das Recht behalten, ihre Rolle mit auswählen. „@everyone“ gilt nicht als Rolle.",
            "Chosen roles replace the usual ones. Choose the role of the moderators as well if they should keep the right. \"@everyone\" does not count as a role.",
        ),
    );
    let mut roles = server_menu(
        &format!("wm:s:right-roles:0:{id}"),
        cx.t("Rollen mit diesem Recht", "Roles with this right"),
        SelectMenuType::Role,
        None,
    );
    // NOTE: An empty choice would leave the right to administrators. That has
    // its own button, so that nobody does it by accident.
    roles.min_values = Some(1);
    roles.max_values = Some(MAX_ROLES);
    let current = cx.settings.rights.get(&right).into_iter().flatten();
    let current = current.filter_map(|role| Id::new_checked(*role));
    let current: Vec<_> = current.map(SelectDefaultValue::Role).collect();
    roles.default_values = (!current.is_empty()).then_some(current);
    let secondary = |id: String, de, en| button(id, cx.t(de, en), ButtonStyle::Secondary);
    View::new(text).row(roles).buttons(vec![
        secondary(format!("wm:s:right-normal:0:{id}"), "Üblich", "Usual"),
        secondary(
            format!("wm:s:right-admins:0:{id}"),
            "Nur Administratoren",
            "Administrators only",
        ),
        secondary("wm:s:rights:0".into(), "Alle Rechte", "All rights"),
    ])
}

/// Opened from the page about the website, see `website.rs`.
fn website_form(cx: &Context) -> Form {
    let website = &cx.settings.website;
    let mut local = option(
        cx.t("Im lokalen Netzwerk", "In the local network"),
        cx.t("Für Administratoren", "For administrators"),
        "local",
    );
    local.default = website.enabled;
    let mut players = option(
        cx.t("Auch für Spieler", "For players too"),
        cx.t(
            "Mit Domain auch aus dem Internet",
            "With a domain also from the internet",
        ),
        "players",
    );
    players.default = cx.settings.has(Feature::PlayerWebsite);
    let mut on = multi_menu(
        "enabled",
        cx.t("Nichts gewählt = aus", "Nothing chosen = off"),
        vec![local, players],
        2,
    );
    on.required = Some(false);
    let domain = website.domain.clone().unwrap_or_default();
    let portals: Vec<_> = website.portals.iter().map(String::as_str).collect();
    Form {
        id: "wm:s:website:0".into(),
        title: cx.t("Webseite", "Website").into(),
        fields: vec![
            field(cx.t("Eingeschaltet", "Switched on"), "", on),
            field(
                cx.t("Port im lokalen Netzwerk", "Port in the local network"),
                cx.t(
                    "Ist er belegt, wird ein Ausweichport genommen",
                    "If it is taken, a fallback port is used",
                ),
                line("port", website.port.to_string(), true, 5),
            ),
            // NOTE: The agreement must stay in this text, because the bot
            // accepts the terms in the name of whoever enters a domain.
            field(
                cx.t("Domain für das Internet", "Domain for the internet"),
                cx.t(
                    "Leer = nicht im Internet. Mit einer Domain stimmst du den Bedingungen von Let's Encrypt zu.",
                    "Empty = not on the internet. With a domain you agree to the terms of Let's Encrypt.",
                ),
                line("domain", domain, false, 253),
            ),
            field(
                cx.t("Port für das Internet", "Port for the internet"),
                cx.t(
                    "Der Router muss Port 443 an diesen Port weiterleiten",
                    "The router has to forward port 443 to this port",
                ),
                line("public_port", website.public_port.to_string(), true, 5),
            ),
            field(
                cx.t("Portale von anderen", "Portals of others"),
                cx.t(
                    "Adressen, eine pro Zeile. Nur eintragen, wem du vertraust: Sie handeln für alle, die sich anmelden.",
                    "Addresses, one per line. Only those you trust: they act for everybody who signs in there.",
                ),
                paragraph("portals", portals.join("\n"), false, 1000),
            ),
        ],
    }
}

fn read_website_form(s: &mut Settings, input: &Input) -> Result<()> {
    let is_on = |choice: &str| input.choices("enabled").iter().any(|c| c == choice);
    s.website.enabled = is_on("local");
    if is_on("players") {
        s.features.insert(Feature::PlayerWebsite);
    } else {
        s.features.remove(&Feature::PlayerWebsite);
    }
    s.website.port = input.number("port")?;
    let domain = input.text("domain");
    s.website.domain = (!domain.is_empty())
        .then(|| parse_domain(domain))
        .transpose()?;
    s.website.public_port = input.number("public_port")?;
    let portals = input.text("portals").lines();
    s.website.portals = portals
        .filter(|line| !line.trim().is_empty())
        .map(parse_portal)
        .collect::<Result<_>>()?;
    Ok(())
}

fn quest_form(cx: &Context) -> Form {
    let s = &cx.settings;
    let switches = [
        (
            "min",
            cx.t("Mindestlevel prüfen", "Check minimum level"),
            s.check_min_level,
        ),
        (
            "max",
            cx.t("Höchstlevel prüfen", "Check maximum level"),
            s.check_max_level,
        ),
        (
            "auto",
            cx.t("Plätze automatisch vergeben", "Give places automatically"),
            s.auto_select,
        ),
    ];
    let options = switches.map(|(id, name, on)| {
        let mut option = option(name, "", id);
        option.default = on;
        option
    });
    let mut switches = multi_menu("switches", "…", options.into(), 3);
    switches.required = Some(false);
    Form {
        id: "wm:s:quests:0".into(),
        title: cx.t("Questregeln", "Quest rules").into(),
        fields: vec![
            field(
                cx.t("Mindestzahl an Spielern", "Minimum number of players"),
                cx.t(
                    "Gilt für jede Quest, ohne DM",
                    "For every quest, without the DM",
                ),
                line("players", s.min_players.to_string(), true, 2),
            ),
            field(cx.t("Eingeschaltet", "Switched on"), "", switches),
            field(
                cx.t("Zeitzone", "Time zone"),
                cx.t("Beispiel: Europe/Berlin", "Example: Europe/London"),
                line("zone", s.time_zone.clone(), true, 50),
            ),
        ],
    }
}

fn read_quest_form(s: &mut Settings, input: &Input) -> Result<()> {
    let on = |id: &str| input.choices("switches").iter().any(|v| v == id);
    s.min_players = input.number("players")?;
    (s.check_min_level, s.check_max_level, s.auto_select) = (on("min"), on("max"), on("auto"));
    s.time_zone = input.text("zone").into();
    Ok(())
}

fn level_form(cx: &Context) -> Form {
    let s = &cx.settings;
    let mut transfer = option(
        cx.t(
            "DM-XP auf eigene Charaktere übertragbar",
            "DM XP can be given to own characters",
        ),
        "",
        "yes",
    );
    transfer.default = s.dm_xp_transfer;
    let mut transfer = multi_menu("transfer", cx.t("Aus", "Off"), vec![transfer], 1);
    transfer.required = Some(false);
    Form {
        id: "wm:s:levels:0".into(),
        title: cx.t("Levelkosten", "Level costs").into(),
        fields: vec![
            field(
                cx.t("Höchstlevel", "Maximum level"),
                "",
                line("max", s.max_level.to_string(), true, 3),
            ),
            field(
                cx.t("XP von Level 1 auf 2", "XP from level 1 to 2"),
                cx.t(
                    "0 schaltet die Berechnung aus",
                    "0 switches the calculation off",
                ),
                line("base", s.level_cost_base.to_string(), true, 7),
            ),
            field(
                cx.t(
                    "Zusätzliche XP je weiterem Level",
                    "Additional XP per further level",
                ),
                "",
                line("step", s.level_cost_step.to_string(), true, 7),
            ),
            field(
                cx.t("Einzelne Level abweichend", "Exceptions for single levels"),
                cx.t(
                    "Beispiel: 3=14, 4=12 (von 3 auf 4 kostet 14)",
                    "Example: 3=14, 4=12 (3 to 4 costs 14)",
                ),
                paragraph(
                    "table",
                    format_pairs(&s.level_costs, ToString::to_string),
                    false,
                    1000,
                ),
            ),
            field("DM-XP", "", transfer),
        ],
    }
}

fn read_level_form(s: &mut Settings, input: &Input) -> Result<()> {
    s.max_level = input.number("max")?;
    s.level_cost_base = input.number("base")?;
    s.level_cost_step = input.number("step")?;
    s.level_costs = parse_pairs(input.text("table"), |level| level.parse().ok())?;
    s.dm_xp_transfer = !input.choices("transfer").is_empty();
    Ok(())
}

/// Preview of the complete table, so that nobody is surprised by a formula.
fn level_table(cx: &Context) -> View {
    let s = cx.guild.settings();
    let mut text = cx.t("**Levelkosten**", "**Level costs**").to_owned();
    for level in 1..s.max_level {
        let cost = match s.level_cost(level) {
            Some(cost) => format!("{cost} XP"),
            None => cx.t("nicht eingestellt", "not configured").into(),
        };
        text.push_str(&format!("\n{level} → {}: {cost}", level + 1));
    }
    View::new(text).buttons(vec![
        button(
            "wm:s:ask-levels:0",
            cx.t("Ändern", "Change"),
            ButtonStyle::Primary,
        ),
        button(
            "wm:s:show:0",
            cx.t("Zurück", "Back"),
            ButtonStyle::Secondary,
        ),
    ])
}

fn reward_form(cx: &Context) -> Form {
    let s = &cx.settings;
    let amount = |id, value: u64| line(id, value.to_string(), true, 7);
    let difficulty = |d: &Difficulty| difficulty_id(*d).to_owned();
    Form {
        id: "wm:s:rewards:0".into(),
        title: cx.t("Belohnungen", "Rewards").into(),
        fields: vec![
            field(
                cx.t("Spieler: XP je Quest", "Players: XP per quest"),
                "",
                amount("player-quest", s.player_reward.per_quest),
            ),
            field(
                cx.t("Spieler: XP je Stunde", "Players: XP per hour"),
                "",
                amount("player-hour", s.player_reward.per_hour),
            ),
            field(
                cx.t("DM: XP je Quest", "DM: XP per quest"),
                "",
                amount("dm-quest", s.dm_reward.per_quest),
            ),
            field(
                cx.t("DM: XP je Stunde", "DM: XP per hour"),
                "",
                amount("dm-hour", s.dm_reward.per_hour),
            ),
            field(
                cx.t("Prozent nach Schwierigkeit", "Percent by difficulty"),
                cx.t(
                    "easy, normal, hard, deadly; Beispiel: easy=50, hard=150",
                    "Example: easy=50, hard=150",
                ),
                line(
                    "percent",
                    format_pairs(&s.difficulty_percent, difficulty),
                    false,
                    100,
                ),
            ),
        ],
    }
}

fn read_reward_form(s: &mut Settings, input: &Input) -> Result<()> {
    s.player_reward.per_quest = input.number("player-quest")?;
    s.player_reward.per_hour = input.number("player-hour")?;
    s.dm_reward.per_quest = input.number("dm-quest")?;
    s.dm_reward.per_hour = input.number("dm-hour")?;
    s.difficulty_percent = parse_pairs(input.text("percent"), parse_difficulty)?;
    Ok(())
}

fn content_form(cx: &Context) -> Form {
    let s = &cx.settings;
    let names = |list: &BTreeSet<String>| {
        let names: Vec<_> = list.iter().map(String::as_str).collect();
        // Discord refuses forms with longer values.
        names.join("\n").chars().take(4000).collect::<String>()
    };
    let forum = s.rules_forum.and_then(Id::new_checked);
    let mut forum = server_menu(
        "forum",
        cx.t("Kein Forum", "No forum"),
        SelectMenuType::Channel,
        forum.map(SelectDefaultValue::Channel),
    );
    forum.channel_types = Some(vec![ChannelType::GuildForum]);
    forum.required = Some(false);
    let channel = s.moderator_channel.and_then(Id::new_checked);
    let mut channel = server_menu(
        "moderators",
        cx.t("Kein Kanal", "No channel"),
        SelectMenuType::Channel,
        channel.map(SelectDefaultValue::Channel),
    );
    channel.channel_types = Some(vec![ChannelType::GuildText]);
    channel.required = Some(false);
    let hint = cx.t(
        "Ein Name je Zeile, wie auf D&D Beyond; „homebrew“ für alles Selbstgemachte",
        "One name per line, as on D&D Beyond; \"homebrew\" for all homebrew",
    );
    Form {
        id: "wm:s:contents:0".into(),
        title: cx.t("Inhalte und Forum", "Contents and forum").into(),
        fields: vec![
            field(
                cx.t("Erlaubte Inhalte", "Allowed contents"),
                hint,
                paragraph("allowed", names(&s.allowed_content), false, 4000),
            ),
            field(
                cx.t("Gesperrte Inhalte", "Blocked contents"),
                cx.t(
                    "Hinweis bei der Prüfung und vor der Session; auch Zauber, Talente und Merkmale",
                    "Hint in the report and before a session; also spells, feats and features",
                ),
                paragraph("blocked", names(&s.blocked_content), false, 4000),
            ),
            field(
                cx.t(
                    "Forum für veröffentlichte Regeln",
                    "Forum for published rules",
                ),
                "",
                forum,
            ),
            field(
                cx.t("Kanal für Moderatoren", "Channel for moderators"),
                cx.t(
                    "Auffällige Charaktere; ohne Kanal erfährt es, wer sie freigegeben hat",
                    "Characters to look at; without a channel, whoever approved them is told",
                ),
                channel,
            ),
        ],
    }
}

fn read_content_form(s: &mut Settings, input: &Input) -> Result<()> {
    let names = |id| {
        let lines = input
            .text(id)
            .lines()
            .map(|line| line.trim().to_lowercase());
        lines.filter(|line| !line.is_empty()).collect()
    };
    s.allowed_content = names("allowed");
    s.blocked_content = names("blocked");
    s.moderator_channel = match input.text("moderators") {
        "" => None,
        id => Some(parse_number(id)?),
    };
    s.rules_forum = match input.text("forum") {
        "" => None,
        id => Some(parse_number(id)?),
    };
    Ok(())
}

fn format_pairs<K, V: ToString>(pairs: &BTreeMap<K, V>, name: impl Fn(&K) -> String) -> String {
    let pairs = pairs
        .iter()
        .map(|(k, v)| format!("{}={}", name(k), v.to_string()));
    pairs.collect::<Vec<_>>().join(", ")
}

/// `3=14, 4=12`, separated by commas or lines.
fn parse_pairs<K: Ord, V: std::str::FromStr>(
    text: &str,
    key: impl Fn(&str) -> Option<K>,
) -> Result<BTreeMap<K, V>> {
    text.split([',', '\n'])
        .filter(|part| !part.trim().is_empty())
        .map(|part| {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            let name = key(name.trim()).ok_or_else(|| {
                refusal(
                    format!(
                        "„{}“ ist nicht verständlich. Beispiel: 3=14, 4=12",
                        part.trim()
                    ),
                    format!("Cannot understand \"{}\". Example: 3=14, 4=12", part.trim()),
                )
            })?;
            Ok((name, parse_number(value)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_survive_editing() {
        let level = |text: &str| text.parse::<u8>().ok();
        let pairs: BTreeMap<u8, u64> = parse_pairs("4=12, 3 = 14\n", level).unwrap();
        assert_eq!(format_pairs(&pairs, ToString::to_string), "3=14, 4=12");
        for wrong in ["x=1", "3", "3=x"] {
            assert!(parse_pairs::<u8, u64>(wrong, level).is_err(), "{wrong}");
        }
        assert!(parse_pairs::<u8, u64>("", level).unwrap().is_empty());
    }
}
