//! Private safety-boundary pages, shared by Discord and the authenticated web UI.
use super::{
    characters::{chosen, home_button},
    ui::{button, field, menu, multi_menu, option, paragraph, Context, Form, Input, Reply, View},
};
use anyhow::Result;
use twilight_model::channel::message::component::ButtonStyle;
use westmarch_core::{
    boundaries::{Profile, MAX_BOUNDARY_TEXT},
    guild::refusal,
};

fn character(id: u64) -> Option<u64> {
    (id != 0).then_some(id)
}

fn labels(cx: &Context) -> [&'static str; 4] {
    [
        cx.t("Harte Grenzen", "Hard limits"),
        cx.t("Weiche Grenzen", "Soft limits"),
        cx.t("Vorwarnungen", "Advance warnings"),
        cx.t("Weitere Hinweise", "Other notes"),
    ]
}

fn text(cx: &Context, profile: &Profile) -> String {
    let values = [
        &profile.hard,
        &profile.soft,
        &profile.warnings,
        &profile.notes,
    ];
    let mut result = String::new();
    for (label, value) in labels(cx).into_iter().zip(values) {
        if !value.is_empty() {
            result.push_str(&format!("\n\n**{label}**\n{value}"));
        }
    }
    if result.is_empty() {
        result.push_str(cx.t("\nKeine Angaben gespeichert.", "\nNo saved boundaries."));
    }
    result
}

fn privacy(cx: &Context) -> &'static str {
    cx.t(
        "Freiwillig. Nur du und bei aktivierter Freigabe der zuständige DM einer Quest, für die du ausgewählt bist, sehen diese Angaben. Du kannst die Freigabe jederzeit widerrufen oder alles löschen. Alte Sicherungen können gelöschte Angaben noch als lesbaren Text enthalten.",
        "Voluntary. Only you and, if sharing is enabled, the responsible DM of a quest for which you are selected can see this information. You can revoke sharing or delete everything at any time. Older backups may still contain deleted information as readable text.",
    )
}

fn owner_page(cx: &Context, id: u64) -> Result<View> {
    let profile = cx.guild.boundary_profile(&cx.actor, character(id))?;
    let heading = if id == 0 {
        cx.t(
            "**Meine Spielgrenzen – Konto**",
            "**My safety boundaries – account**",
        )
        .to_owned()
    } else {
        let c = cx.guild.own_character(&cx.actor, id)?;
        format!(
            "**{} – {}**",
            cx.t("Spielgrenzen", "Safety boundaries"),
            c.name
        )
    };
    let status = if profile.share {
        cx.t(
            "Freigabe an zuständige DMs aktiv",
            "Sharing with responsible DMs enabled",
        )
    } else {
        cx.t("Privat – nur du", "Private – only you")
    };
    let body = format!(
        "{heading}\n{status}{}\n\n{}",
        text(cx, &profile),
        privacy(cx)
    );
    let mut buttons = vec![button(
        format!("wm:v:edit-boundaries:{id}"),
        cx.t("Bearbeiten / Freigabe", "Edit / sharing"),
        ButtonStyle::Primary,
    )];
    if !profile.is_empty() {
        buttons.push(button(
            format!("wm:v:ask-delete-boundaries:{id}"),
            cx.t("Diesen Bereich löschen", "Delete this profile"),
            ButtonStyle::Danger,
        ));
    }
    if id == 0 {
        buttons.push(button(
            "wm:v:ask-delete-all-boundaries:0",
            cx.t("Alle Spielgrenzen löschen", "Delete all safety boundaries"),
            ButtonStyle::Danger,
        ));
        buttons.push(button(
            "wm:c:list:0",
            cx.t("Charaktere", "Characters"),
            ButtonStyle::Secondary,
        ));
        buttons.push(home_button(cx));
    } else {
        buttons.push(button(
            format!("wm:c:show:{id}"),
            cx.t("Zum Charakter", "Back to character"),
            ButtonStyle::Secondary,
        ));
        buttons.push(button(
            "wm:v:boundaries:0",
            cx.t("Kontoweite Grenzen", "Account boundaries"),
            ButtonStyle::Secondary,
        ));
    }
    Ok(View::new(body).buttons(buttons))
}

fn edit_form(cx: &Context, id: u64) -> Result<Form> {
    let p = cx.guild.boundary_profile(&cx.actor, character(id))?;
    let mut share = option(
        cx.t(
            "Zuständiger DM nach Auswahl",
            "Responsible DM after selection",
        ),
        "",
        "yes",
    );
    share.default = p.share;
    let mut sharing = multi_menu("share", cx.t("Nur ich", "Only me"), vec![share], 1);
    sharing.required = Some(false);
    let mut fields = labels(cx)
        .into_iter()
        .zip([
            ("hard", p.hard),
            ("soft", p.soft),
            ("warnings", p.warnings),
            ("notes", p.notes),
        ])
        .map(|(label, (key, value))| {
            field(
                label,
                "",
                paragraph(key, value, false, MAX_BOUNDARY_TEXT as u16),
            )
        })
        .collect::<Vec<_>>();
    fields.push(field(
        cx.t("Freiwillige Freigabe", "Voluntary sharing"),
        cx.t(
            "Nur an den DM nach deiner Auswahl. Abwählen oder leere Felder speichern zum Widerruf.",
            "Only to the DM after selection. Deselect or save empty fields to revoke.",
        ),
        sharing,
    ));
    Ok(Form {
        id: format!("wm:v:save-boundaries:{id}"),
        title: cx
            .t("Spielgrenzen bearbeiten", "Edit safety boundaries")
            .into(),
        fields,
    })
}

pub(super) fn owner(cx: &Context, action: &str, id: u64, input: &Input) -> Result<Reply> {
    match action {
        "boundaries" => owner_page(cx, id).map(Reply::Show),
        "edit-boundaries" => edit_form(cx, id).map(Reply::Ask),
        "save-boundaries" => {
            let profile = Profile {
                hard: input.text("hard").into(),
                soft: input.text("soft").into(),
                warnings: input.text("warnings").into(),
                notes: input.text("notes").into(),
                share: input.choices("share").iter().any(|v| v == "yes"),
            };
            cx.guild
                .set_boundary_profile(&cx.actor, character(id), profile)?;
            owner_page(cx, id).map(Reply::Show)
        }
        "ask-delete-boundaries" | "ask-delete-all-boundaries" => {
            cx.guild.boundary_profile(&cx.actor, character(id))?;
            let all = action == "ask-delete-all-boundaries";
            let confirm = if all {
                "delete-all-boundaries:0".into()
            } else {
                format!("delete-boundaries:{id}")
            };
            let title = if all {
                cx.t("Alle persönlichen Spielgrenzen unwiderruflich aus dem aktuellen Datensatz löschen?", "Delete all personal safety boundaries from the current record?")
            } else {
                cx.t(
                    "Diesen Bereich unwiderruflich aus dem aktuellen Datensatz löschen?",
                    "Delete this profile from the current record?",
                )
            };
            Ok(Reply::Show(
                View::new(format!("{title}\n\n{}", privacy(cx))).buttons(vec![
                    button(
                        format!("wm:v:{confirm}"),
                        cx.t("Löschen", "Delete"),
                        ButtonStyle::Danger,
                    ),
                    button(
                        format!("wm:v:boundaries:{id}"),
                        cx.t("Abbrechen", "Cancel"),
                        ButtonStyle::Secondary,
                    ),
                ]),
            ))
        }
        "delete-boundaries" => {
            cx.guild
                .set_boundary_profile(&cx.actor, character(id), Profile::default())?;
            owner_page(cx, id).map(Reply::Show)
        }
        "delete-all-boundaries" => {
            cx.guild.delete_all_boundaries(&cx.actor)?;
            owner_page(cx, 0).map(Reply::Show)
        }
        _ => Ok(Reply::Say(super::characters::unknown(cx))),
    }
}

/// A DM chooses one consenting profile at a time. That keeps the sensitive
/// text within a private message, without a downloadable report or DM copy.
pub(super) fn quest_page(cx: &Context, id: u64) -> Result<View> {
    let profiles = cx.guild.quest_boundaries(&cx.actor, id)?;
    let mut view = View::new(cx.t(
        "**Freigegebene Spielgrenzen**\nNur ausgewählte Spieler mit ausdrücklicher Freigabe. Bitte vertraulich behandeln und vor der Runde erneut prüfen.",
        "**Shared safety boundaries**\nOnly selected players with explicit consent. Keep confidential and review again before play.",
    ));
    if profiles.is_empty() {
        view.text
            .push_str(cx.t("\nKeine freigegebenen Angaben.", "\nNo shared boundaries."));
    }
    for (scope, account) in [("account", true), ("character", false)] {
        let options = profiles
            .iter()
            .filter(|p| {
                if account {
                    p.account.is_some()
                } else {
                    p.specific.is_some()
                }
            })
            .map(|p| {
                let about = cx.t("Freigegebenes Profil", "Shared profile");
                option(&p.character, about, p.user.to_string())
            })
            .collect::<Vec<_>>();
        if !options.is_empty() {
            let label = if account {
                cx.t("Kontoweite Grenzen", "Account boundaries")
            } else {
                cx.t("Charakterbezogene Grenzen", "Character boundaries")
            };
            view = view.row(menu(
                &format!("wm:q:boundaries-{scope}:{id}"),
                label,
                options,
            ));
        }
    }
    Ok(view.buttons(vec![button(
        format!("wm:q:show:{id}"),
        cx.t("Zur Quest", "Back to quest"),
        ButtonStyle::Secondary,
    )]))
}

pub(super) fn quest_profile(cx: &Context, id: u64, account: bool, input: &Input) -> Result<View> {
    let user = chosen(input)?;
    let profiles = cx.guild.quest_boundaries(&cx.actor, id)?;
    let profile = profiles.iter().find(|p| p.user == user);
    let chosen = profile.and_then(|p| {
        let value = if account {
            p.account.as_ref()
        } else {
            p.specific.as_ref()
        };
        value.map(|value| (p, value))
    });
    let Some((person, value)) = chosen else {
        return Err(refusal(
            "Diese Freigabe ist nicht verfügbar.",
            "This shared profile is not available.",
        ));
    };
    let scope = if account {
        cx.t("Kontoweit", "Account-wide")
    } else {
        cx.t("Charakterbezogen", "Character-specific")
    };
    Ok(View::new(format!(
        "**{}** · <@{user}> · {scope}{}",
        person.character,
        text(cx, value)
    ))
    .buttons(vec![button(
        format!("wm:q:boundaries:{id}"),
        cx.t("Zurück / Aktualisieren", "Back / refresh"),
        ButtonStyle::Secondary,
    )]))
}
