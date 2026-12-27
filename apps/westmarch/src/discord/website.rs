//! Page about the website for administrators: address and code for signing in,
//! `wm:p:<action>:0`. The website itself is in `crate::web`.
use super::{
    characters::home_button,
    ui::{button, Context, View},
};
use crate::web::Logins;
use anyhow::Result;
use twilight_model::channel::message::component::ButtonStyle;
use westmarch_core::guild::refusal;

pub fn handle(cx: &Context, logins: &Logins, action: &str) -> Result<View> {
    if !cx.actor.admin {
        return Err(refusal(
            "Die Webseite ist nur für Administratoren.",
            "The website is for administrators only.",
        ));
    }
    match action {
        "code" => {
            let code = logins.new_code(cx.actor.user)?;
            Ok(page(cx, logins, &format!("{} `{code}`\n{}",
                cx.t("Dein Code:", "Your code:"),
                cx.t(
                    "Er gilt fünf Minuten und nur einmal. Gib ihn niemandem, sonst kann die Person in deinem Namen handeln.",
                    "It is valid for five minutes and works once. Do not give it to anyone, or they can act in your name.",
                ),
            )))
        }
        "sign-out" => {
            logins.sign_out_everywhere(cx.actor.user);
            let text = cx.t(
                "Du bist jetzt auf allen Geräten abgemeldet.",
                "You are now signed out on all devices.",
            );
            Ok(page(cx, logins, text))
        }
        _ => Ok(page(cx, logins, "")),
    }
}

fn page(cx: &Context, logins: &Logins, notice: &str) -> View {
    let addresses = logins.addresses();
    let open = cx.settings.website.is_open_for(&cx.actor) && !addresses.is_empty();
    let mut text = cx.t("**Webseite**\n", "**Website**\n").to_owned();
    if open {
        text.push_str(cx.t(
            "Nur aus dem Netzwerk erreichbar, in dem der Bot läuft:",
            "Reachable only from the network in which the bot is running:",
        ));
        for address in addresses {
            text.push_str(&format!("\n{address}"));
        }
    } else {
        text.push_str(cx.t(
            "Die Webseite läuft gerade nicht. Nach dem Einschalten dauert es einige Sekunden.",
            "The website is not running. It takes a few seconds after switching it on.",
        ));
    }
    if !notice.is_empty() {
        text.push_str(&format!("\n\n{notice}"));
    }
    let mut buttons = Vec::new();
    if open {
        buttons.push(button(
            "wm:p:code:0",
            cx.t("Code zum Anmelden", "Code for signing in"),
            ButtonStyle::Primary,
        ));
        buttons.push(button(
            "wm:p:sign-out:0",
            cx.t("Überall abmelden", "Sign out everywhere"),
            ButtonStyle::Secondary,
        ));
    }
    let settings = cx.t("Einstellungen der Webseite", "Website settings");
    buttons.push(button(
        "wm:s:ask-website:0",
        settings,
        ButtonStyle::Secondary,
    ));
    buttons.push(home_button(cx));
    View::new(text).buttons(buttons)
}
