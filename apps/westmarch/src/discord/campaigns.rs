//! Pages for campaigns and their entries.
use super::{
    characters::{chosen, home_button, unknown},
    ui::{button, field, line, menu, option, paragraph, Context, Form, Input, Reply, View},
};
use anyhow::Result;
use twilight_model::channel::message::component::{ButtonStyle, Component, SelectMenu};
use westmarch_core::{
    campaigns::{Campaign, CampaignEntry, EntryKind, EntryText, Visibility},
    settings::Right,
};

const KINDS: [EntryKind; 5] = [
    EntryKind::Chapter,
    EntryKind::Event,
    EntryKind::World,
    EntryKind::Npc,
    EntryKind::Faction,
];
const VISIBILITIES: [Visibility; 4] = [
    Visibility::Public,
    Visibility::Members,
    Visibility::Dms,
    Visibility::Private,
];
/// Completed quests listed on the page of a campaign.
const SHOWN_QUESTS: usize = 10;

/// Buttons and forms, `wm:k:<action>:<campaign, entry or quest>:<rest>`.
pub fn handle(cx: &Context, action: &str, id: u64, rest: &str, input: &Input) -> Result<Reply> {
    let (guild, actor) = (cx.guild, &cx.actor);
    let page = |campaign: Campaign| Ok(Reply::Show(details(cx, &campaign, 0)?));
    let entry_page = |entry: CampaignEntry| Ok(Reply::Show(entry_details(cx, &entry)));
    match action {
        "list" => list(cx, usize::try_from(id)?).map(Reply::Show),
        "pick" => page(guild.campaign(chosen(input)?)?),
        "show" => {
            let page = rest.parse().unwrap_or(0);
            details(cx, &guild.campaign(id)?, page).map(Reply::Show)
        }
        "new" => Ok(Reply::Ask(campaign_form(cx, None))),
        "edit" => Ok(Reply::Ask(campaign_form(cx, Some(&guild.campaign(id)?)))),
        "save" => {
            let existing = (id > 0).then_some(id);
            let (title, summary) = (input.text("title"), input.text("summary"));
            page(guild.save_campaign(actor, existing, title, summary)?)
        }
        "end" => page(guild.end_campaign(actor, id, true)?),
        "continue" => page(guild.end_campaign(actor, id, false)?),

        "entry" => entry_page(guild.campaign_entry(actor, chosen(input)?)?),
        "show-entry" => entry_page(guild.campaign_entry(actor, id)?),
        "versions" => versions(cx, id).map(Reply::Show),
        "new-entry" => Ok(Reply::Ask(entry_form(cx, id, None))),
        "edit-entry" => {
            let entry = guild.campaign_entry(actor, id)?;
            Ok(Reply::Ask(entry_form(cx, id, Some(&entry))))
        }
        "add-entry" => {
            let (visibility, text) = read_entry_form(input);
            let kind = find(&KINDS, kind_id, input.text("kind")).unwrap_or(EntryKind::Event);
            entry_page(guild.add_campaign_entry(actor, id, kind, visibility, &text)?)
        }
        "save-entry" => {
            let seen = super::ui::parse_number(rest)?;
            let (visibility, text) = read_entry_form(input);
            entry_page(guild.change_campaign_entry(actor, id, seen, visibility, &text)?)
        }

        "choose" => choose(cx, id).map(Reply::Show),
        "assign" => {
            let campaign = Some(chosen(input)?).filter(|id| *id > 0);
            let quest = guild.set_quest_campaign(actor, id, campaign)?;
            super::quests::details(cx, &quest).map(Reply::Show)
        }
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

fn secondary(cx: &Context, id: &str, de: &str, en: &str) -> Component {
    button(id, cx.t(de, en), ButtonStyle::Secondary)
}

// NOTE: These names are part of the forms, so they do not depend on the
// language.
fn kind_id(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::Chapter => "chapter",
        EntryKind::Event => "event",
        EntryKind::World => "world",
        EntryKind::Npc => "npc",
        EntryKind::Faction => "faction",
    }
}

fn kind_name(cx: &Context, kind: EntryKind) -> &'static str {
    let (de, en) = match kind {
        EntryKind::Chapter => ("📖 Kapitel", "📖 Chapter"),
        EntryKind::Event => ("🕰️ Ereignis", "🕰️ Event"),
        EntryKind::World => ("🌍 Weltzustand", "🌍 State of the world"),
        EntryKind::Npc => ("🧑 NPC", "🧑 NPC"),
        EntryKind::Faction => ("🛡️ Fraktion", "🛡️ Faction"),
    };
    cx.lang().text(de, en)
}

fn visibility_id(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Public => "public",
        Visibility::Members => "members",
        Visibility::Dms => "dms",
        Visibility::Private => "private",
    }
}

fn visibility_name(cx: &Context, visibility: Visibility) -> &'static str {
    let (de, en) = match visibility {
        Visibility::Public => ("Alle", "Everyone"),
        Visibility::Members => ("Teilnehmer und DMs", "Participants and DMs"),
        Visibility::Dms => ("Nur DMs", "DMs only"),
        Visibility::Private => ("Nur ich", "Only me"),
    };
    cx.lang().text(de, en)
}

fn find<T: Copy>(all: &[T], id: fn(T) -> &'static str, wanted: &str) -> Option<T> {
    all.iter().copied().find(|value| id(*value) == wanted)
}

fn campaign_menu(cx: &Context, id: &str, campaigns: &[Campaign]) -> Option<Component> {
    let options: Vec<_> = campaigns
        .iter()
        .map(|c| option(&c.title, state(cx, c), c.id.to_string()))
        .collect();
    let placeholder = cx.t("Kampagne öffnen …", "Open a campaign …");
    (!options.is_empty()).then(|| menu(id, placeholder, options).into())
}

fn state(cx: &Context, campaign: &Campaign) -> &'static str {
    if campaign.ended {
        cx.lang().text("🏁 Beendet", "🏁 Ended")
    } else {
        cx.lang().text("⚔️ Läuft", "⚔️ Running")
    }
}

fn list(cx: &Context, page: usize) -> Result<View> {
    let campaigns = cx.guild.campaigns()?;
    let mut view = View::new(cx.t("**Kampagnen**", "**Campaigns**"));
    let (shown, mut buttons) = cx.page(&campaigns, page, |p| format!("wm:k:list:{p}"));
    match campaign_menu(cx, "wm:k:pick:0", shown) {
        Some(menu) => view = view.row(menu),
        None => view.text.push_str(cx.t(
            "\nNoch gibt es keine Kampagnen.",
            "\nThere are no campaigns yet.",
        )),
    }
    if cx.may(Right::ShapeCampaigns) {
        buttons.push(button(
            "wm:k:new:0",
            cx.t("Neue Kampagne", "New campaign"),
            ButtonStyle::Primary,
        ));
    }
    buttons.push(home_button(cx));
    Ok(view.buttons(buttons))
}

fn details(cx: &Context, campaign: &Campaign, page: usize) -> Result<View> {
    let id = campaign.id;
    let mut text = format!(
        "## {}\n{}\n\n{}",
        campaign.title,
        state(cx, campaign),
        campaign.summary
    );
    if !campaign.quests.is_empty() {
        text.push_str(cx.t("\n\n**Gespielte Quests**", "\n\n**Quests played**"));
        for quest in campaign.quests.iter().rev().take(SHOWN_QUESTS) {
            let quest = cx.guild.quest(&cx.actor, *quest)?;
            text.push_str(&format!("\n• {}", quest.info.title));
        }
    }
    let mut entries = cx.guild.campaign_entries(&cx.actor, id)?;
    // The newest events matter most.
    entries.reverse();
    let (shown, mut buttons) = cx.page(&entries, page, |p| format!("wm:k:show:{id}:{p}"));
    let options: Vec<_> = shown
        .iter()
        .filter_map(|entry| {
            let title = &entry.text()?.title;
            let about = kind_name(cx, entry.kind);
            Some(option(title, about, entry.id.to_string()))
        })
        .collect();
    let mut view = View::new(text);
    if !options.is_empty() {
        let placeholder = cx.t("Zeitlinie und Welt …", "Timeline and world …");
        view = view.row(menu("wm:k:entry:0", placeholder, options));
    }
    if cx.may(Right::ShapeCampaigns) {
        if campaign.ended {
            let again = format!("wm:k:continue:{id}");
            buttons.push(secondary(cx, &again, "Fortsetzen", "Continue"));
        } else {
            buttons.push(button(
                format!("wm:k:new-entry:{id}"),
                cx.t("Neuer Eintrag", "New entry"),
                ButtonStyle::Primary,
            ));
            buttons.push(secondary(
                cx,
                &format!("wm:k:edit:{id}"),
                "Bearbeiten",
                "Edit",
            ));
            buttons.push(button(
                format!("wm:k:end:{id}"),
                cx.t("Beenden", "End"),
                ButtonStyle::Danger,
            ));
        }
    }
    buttons.push(secondary(
        cx,
        "wm:k:list:0",
        "Alle Kampagnen",
        "All campaigns",
    ));
    Ok(view.buttons(buttons))
}

fn campaign_form(cx: &Context, old: Option<&Campaign>) -> Form {
    let value = |f: fn(&Campaign) -> &String| old.map(f).cloned().unwrap_or_default();
    Form {
        id: format!("wm:k:save:{}", old.map_or(0, |c| c.id)),
        title: cx.t("Kampagne", "Campaign").into(),
        fields: vec![
            field(
                cx.t("Titel", "Title"),
                "",
                line("title", value(|c| &c.title), true, 80),
            ),
            field(
                cx.t("Beschreibung", "Description"),
                cx.t("Können alle lesen", "Everyone can read this"),
                paragraph("summary", value(|c| &c.summary), true, 1000),
            ),
        ],
    }
}

fn entry_text(text: &EntryText) -> String {
    format!("## {}\n{}", text.title, text.body)
}

fn entry_details(cx: &Context, entry: &CampaignEntry) -> View {
    let mut text = format!(
        "{} · {}: {}",
        kind_name(cx, entry.kind),
        cx.t("Sichtbar für", "Visible to"),
        visibility_name(cx, entry.visibility)
    );
    if let Some(version) = entry.versions.last() {
        text.push_str(&format!(
            "\n{}\n\n-# <@{}> · <t:{}:f>",
            entry_text(&version.text),
            version.by,
            version.time
        ));
    }
    let id = entry.id;
    let mut buttons = Vec::new();
    if cx.may(Right::ShapeCampaigns) {
        buttons.push(button(
            format!("wm:k:edit-entry:{id}"),
            cx.t("Bearbeiten", "Edit"),
            ButtonStyle::Primary,
        ));
        if entry.versions.len() > 1 {
            let older = format!("wm:k:versions:{id}");
            buttons.push(secondary(cx, &older, "Versionen", "Versions"));
        }
    }
    let back = format!("wm:k:show:{}", entry.campaign);
    buttons.push(secondary(cx, &back, "Zurück", "Back"));
    View::new(text).buttons(buttons)
}

/// NOTE: For DMs only. An older version may contain what was removed before
/// the entry became visible to players.
fn versions(cx: &Context, id: u64) -> Result<View> {
    let entry = cx.guild.campaign_entry(&cx.actor, id)?;
    if !cx.may(Right::ShapeCampaigns) {
        return Ok(entry_details(cx, &entry));
    }
    let mut text = String::new();
    for version in entry.versions.iter().rev() {
        text.push_str(&format!(
            "<t:{}:f> · <@{}>\n{}\n\n",
            version.time,
            version.by,
            entry_text(&version.text)
        ));
    }
    let back = format!("wm:k:show-entry:{id}");
    Ok(View::new(text).buttons(vec![secondary(cx, &back, "Zurück", "Back")]))
}

fn choice<T: Copy + PartialEq>(
    name: &str,
    all: &[T],
    id: fn(T) -> &'static str,
    label: impl Fn(T) -> &'static str,
    current: Option<T>,
) -> SelectMenu {
    let options = all.iter().map(|value| {
        let mut option = option(label(*value), "", id(*value));
        option.default = current == Some(*value);
        option
    });
    menu(name, "…", options.collect())
}

/// For a new entry, `id` is the campaign; otherwise the entry.
fn entry_form(cx: &Context, id: u64, old: Option<&CampaignEntry>) -> Form {
    let text = old.and_then(CampaignEntry::text);
    let mut fields = vec![
        field(
            cx.t("Titel", "Title"),
            "",
            line("title", text.map_or("", |t| &t.title), true, 80),
        ),
        field(
            "Text",
            "",
            paragraph("body", text.map_or("", |t| &t.body), true, 1500),
        ),
        field(
            cx.t("Sichtbar für", "Visible to"),
            "",
            choice(
                "visibility",
                &VISIBILITIES,
                visibility_id,
                |v| visibility_name(cx, v),
                old.map(|e| e.visibility),
            ),
        ),
    ];
    if old.is_none() {
        let kinds = choice("kind", &KINDS, kind_id, |k| kind_name(cx, k), None);
        fields.insert(0, field(cx.t("Art", "Kind"), "", kinds));
    }
    Form {
        id: match old {
            Some(entry) => format!("wm:k:save-entry:{id}:{}", entry.version),
            None => format!("wm:k:add-entry:{id}"),
        },
        title: cx.t("Eintrag", "Entry").into(),
        fields,
    }
}

fn read_entry_form(input: &Input) -> (Visibility, EntryText) {
    // Without a valid choice, rather show too little than too much.
    let visibility = find(&VISIBILITIES, visibility_id, input.text("visibility"));
    let text = EntryText {
        title: input.text("title").into(),
        body: input.text("body").into(),
    };
    (visibility.unwrap_or(Visibility::Private), text)
}

/// Choose the campaign a quest belongs to.
fn choose(cx: &Context, quest: u64) -> Result<View> {
    let current = cx.guild.quest(&cx.actor, quest)?;
    let title = cx.t(
        "Zu welcher Kampagne gehört",
        "Which campaign does this belong to:",
    );
    let mut options = vec![option(cx.t("Keine", "None"), "", "0")];
    let campaigns = cx.guild.campaigns()?.into_iter().filter(|c| !c.ended);
    let places = super::ui::MAX_ENTRIES - options.len();
    for campaign in campaigns.take(places) {
        options.push(option(&campaign.title, "", campaign.id.to_string()));
    }
    let placeholder = cx.t("Kampagne wählen …", "Choose a campaign …");
    let back = format!("wm:q:show:{quest}");
    Ok(View::new(format!("{title} **{}**?", current.info.title))
        .row(menu(&format!("wm:k:assign:{quest}"), placeholder, options))
        .buttons(vec![secondary(cx, &back, "Zurück", "Back")]))
}
