//! Pages and the forum post for server rules.
use super::{
    characters::{chosen, home_button, unknown},
    ui::{button, field, line, menu, option, paragraph, Context, Form, Input, Reply, View},
};
use anyhow::Result;
use twilight_model::channel::message::component::ButtonStyle;
use westmarch_core::{
    config::Language,
    rules::{Rule, RuleText},
};

/// Buttons and forms, `wm:r:<action>:<rule or page>:<search>`.
pub fn handle(cx: &Context, action: &str, id: u64, search: &str, input: &Input) -> Result<Reply> {
    let (guild, actor) = (cx.guild, &cx.actor);
    let page = |rule: Rule| Ok(Reply::Show(details(cx, &rule)?));
    match action {
        "list" => list(cx, usize::try_from(id)?, search).map(Reply::Show),
        "ask-search" => Ok(Reply::Ask(search_form(cx))),
        "search" => {
            // The search becomes part of button IDs, which are short.
            let search: String = input.text("search").chars().take(60).collect();
            list(cx, 0, &search).map(Reply::Show)
        }
        "pick" => page(guild.rule(chosen(input)?)?),
        "show" => page(guild.rule(id)?),
        "manage" => manage(cx, usize::try_from(id)?).map(Reply::Show),
        "new" => {
            require_moderator(cx)?;
            Ok(Reply::Ask(rule_form(cx, None)))
        }
        "edit" => {
            require_moderator(cx)?;
            Ok(Reply::Ask(rule_form(cx, Some(&guild.rule(id)?))))
        }
        "save" => {
            let text = RuleText {
                category: input.text("category").into(),
                title: input.text("title").into(),
                body: input.text("body").into(),
            };
            let existing = (id > 0).then_some(id);
            page(guild.draft_rule(actor, existing, &text)?)
        }
        "publish" => page(guild.publish_rule(actor, id)?),
        "withdraw" => page(guild.withdraw_rule(actor, id)?),
        "versions" => versions(cx, id).map(Reply::Show),
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

/// NOTE: Drafts and withdrawn rules are visible to moderators only.
fn require_moderator(cx: &Context) -> Result<()> {
    cx.guild.all_rules(&cx.actor).map(|_| ())
}

fn list(cx: &Context, page: usize, search: &str) -> Result<View> {
    let rules = cx.guild.rules(search)?;
    let mut text = cx.t("**Serverregeln**", "**Server rules**").to_owned();
    if !search.is_empty() {
        text.push_str(&format!(" · „{search}“"));
    }
    if rules.is_empty() {
        text.push_str(cx.t("\nKeine Regeln gefunden.", "\nNo rules found."));
    }
    let (shown, mut buttons) = cx.page(&rules, page, |p| format!("wm:r:list:{p}:{search}"));
    let (mut options, mut category) = (Vec::new(), "");
    for rule in shown {
        let Some(version) = rule.published() else {
            continue;
        };
        let rule_text = &version.text;
        if rule_text.category != category {
            category = &rule_text.category;
            text.push_str(&format!("\n**{category}**"));
        }
        text.push_str(&format!("\n• {}", rule_text.title));
        options.push(option(&rule_text.title, category, rule.id.to_string()));
    }
    let mut view = View::new(text);
    if !options.is_empty() {
        let placeholder = cx.t("Regel lesen …", "Read a rule …");
        view = view.row(menu("wm:r:pick:0", placeholder, options));
    }
    buttons.push(button(
        "wm:r:ask-search:0",
        cx.t("Suchen", "Search"),
        ButtonStyle::Primary,
    ));
    if cx.is_moderator() {
        buttons.push(button(
            "wm:r:manage:0",
            cx.t("Verwalten", "Manage"),
            ButtonStyle::Secondary,
        ));
    }
    buttons.push(home_button(cx));
    Ok(view.buttons(buttons))
}

fn search_form(cx: &Context) -> Form {
    Form {
        id: "wm:r:search:0".into(),
        title: cx.t("Regeln durchsuchen", "Search the rules").into(),
        fields: vec![field(
            cx.t("Suchwort", "Search word"),
            "",
            line("search", "", false, 60),
        )],
    }
}

fn rule_text(text: &RuleText) -> String {
    format!("## {}\n*{}*\n\n{}", text.title, text.category, text.body)
}

/// The text for the forum.
pub fn public_text(rule: &Rule, lang: Language) -> String {
    match rule.published() {
        Some(version) => format!(
            "{}\n\n-# Version {} · <t:{}:d>",
            rule_text(&version.text),
            version.number,
            version.time
        ),
        None => lang
            .text(
                "*Diese Regel gilt nicht mehr.*",
                "*This rule is no longer valid.*",
            )
            .into(),
    }
}

fn details(cx: &Context, rule: &Rule) -> Result<View> {
    let moderator = cx.is_moderator();
    let mut buttons = Vec::new();
    let mut text = public_text(rule, cx.lang());
    if moderator {
        let mut add = |action: &str, de, en, style| {
            buttons.push(button(
                format!("wm:r:{action}:{}", rule.id),
                cx.t(de, en),
                style,
            ));
        };
        if let Some(draft) = &rule.draft {
            // The published text can be long, so the draft is shown instead.
            let title = cx.t(
                "**📝 Entwurf, noch nicht öffentlich**",
                "**📝 Draft, not public yet**",
            );
            text = format!("{title}\n{}", rule_text(draft));
            add(
                "publish",
                "Veröffentlichen",
                "Publish",
                ButtonStyle::Success,
            );
        }
        add("edit", "Bearbeiten", "Edit", ButtonStyle::Primary);
        if !rule.versions.is_empty() {
            add("versions", "Versionen", "Versions", ButtonStyle::Secondary);
        }
        if rule.published().is_some() {
            add("withdraw", "Zurückziehen", "Withdraw", ButtonStyle::Danger);
        }
    }
    // Neighbours in the order of the overview, for browsing.
    let rules = cx.guild.rules("")?;
    let mut navigation = Vec::new();
    if let Some(position) = rules.iter().position(|r| r.id == rule.id) {
        let mut add = |neighbour: Option<&Rule>, label| {
            if let Some(neighbour) = neighbour {
                let id = format!("wm:r:show:{}", neighbour.id);
                navigation.push(button(id, label, ButtonStyle::Secondary));
            }
        };
        add(position.checked_sub(1).and_then(|p| rules.get(p)), "◀");
        add(rules.get(position + 1), "▶");
    }
    navigation.push(button(
        "wm:r:list:0",
        cx.t("Alle Regeln", "All rules"),
        ButtonStyle::Secondary,
    ));
    Ok(View::new(text).buttons(buttons).buttons(navigation))
}

fn manage(cx: &Context, page: usize) -> Result<View> {
    let rules = cx.guild.all_rules(&cx.actor)?;
    let (shown, mut buttons) = cx.page(&rules, page, |p| format!("wm:r:manage:{p}"));
    let options: Vec<_> = shown
        .iter()
        .filter_map(|rule| {
            let latest = rule.versions.last().map(|v| &v.text);
            let text = rule.draft.as_ref().or(latest)?;
            let state = match (&rule.draft, rule.published()) {
                (Some(_), _) => cx.t("Entwurf", "Draft"),
                (None, Some(_)) => cx.t("Veröffentlicht", "Published"),
                (None, None) => cx.t("Zurückgezogen", "Withdrawn"),
            };
            Some(option(&text.title, state, rule.id.to_string()))
        })
        .collect();
    let mut view = View::new(cx.t("**Regeln verwalten**", "**Manage rules**"));
    if !options.is_empty() {
        let placeholder = cx.t("Regel öffnen …", "Open a rule …");
        view = view.row(menu("wm:r:pick:0", placeholder, options));
    }
    buttons.push(button(
        "wm:r:new:0",
        cx.t("Neue Regel", "New rule"),
        ButtonStyle::Primary,
    ));
    buttons.push(button(
        "wm:r:list:0",
        cx.t("Zurück", "Back"),
        ButtonStyle::Secondary,
    ));
    Ok(view.buttons(buttons))
}

fn rule_form(cx: &Context, rule: Option<&Rule>) -> Form {
    let latest = rule.and_then(|r| r.draft.as_ref().or(r.versions.last().map(|v| &v.text)));
    let value = |f: fn(&RuleText) -> &String| latest.map(f).cloned().unwrap_or_default();
    Form {
        id: format!("wm:r:save:{}", rule.map_or(0, |r| r.id)),
        title: cx.t("Regel (als Entwurf)", "Rule (as draft)").into(),
        fields: vec![
            field(
                cx.t("Kategorie", "Category"),
                "",
                line("category", value(|t| &t.category), true, 50),
            ),
            field(
                cx.t("Titel", "Title"),
                "",
                line("title", value(|t| &t.title), true, 80),
            ),
            field(
                "Text",
                "",
                paragraph("body", value(|t| &t.body), true, 1600),
            ),
        ],
    }
}

fn versions(cx: &Context, id: u64) -> Result<View> {
    require_moderator(cx)?;
    let rule = cx.guild.rule(id)?;
    let mut text = String::new();
    for version in rule.versions.iter().rev() {
        text.push_str(&format!(
            "**Version {}** · <t:{}:f> · <@{}>\n{}\n\n",
            version.number,
            version.time,
            version.by,
            rule_text(&version.text)
        ));
    }
    Ok(View::new(text).buttons(vec![button(
        format!("wm:r:show:{id}"),
        cx.t("Zurück", "Back"),
        ButtonStyle::Secondary,
    )]))
}
