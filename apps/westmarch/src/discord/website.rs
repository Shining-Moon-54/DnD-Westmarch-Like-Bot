//! Page about the website: addresses and code for signing in, `wm:p:<action>:0`.
//! The website itself is in `crate::web`.
use super::{
    characters::home_button,
    ui::{button, Context, View},
};
use crate::web::{InternetState, Logins};
use anyhow::Result;
use twilight_model::channel::message::component::ButtonStyle;
use westmarch_core::{
    guild::refusal,
    settings::{Feature, Origin},
};

pub fn handle(cx: &Context, logins: &Logins, action: &str) -> Result<View> {
    if !cx.actor.admin && !cx.settings.has(Feature::PlayerWebsite) {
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
    let is_open = |origin| cx.settings.website_is_open_for(&cx.actor, origin);
    let mut text = cx.t("**Webseite**", "**Website**").to_owned();
    let mut open = false;
    let internet = logins.internet().filter(|_| is_open(Origin::Internet));
    let mut explained = false;
    if let Some((address, state)) = internet {
        explained = true;
        open |= state == InternetState::Ready;
        text.push_str(&format!("\n{}", internet_text(cx, &address, state)));
        let portals = &cx.settings.website.portals;
        if !portals.is_empty() {
            text.push('\n');
            text.push_str(cx.t(
                "Auch diese Portale sind erlaubt. Gib deinen Code nirgendwo sonst ein:",
                "These portals are allowed too. Do not enter your code anywhere else:",
            ));
            for portal in portals {
                text.push_str(&format!("\n{portal}"));
            }
        }
    }
    let addresses = logins.addresses();
    if is_open(Origin::LocalNetwork) && !addresses.is_empty() {
        open = true;
        text.push('\n');
        text.push_str(cx.t(
            "Nur aus dem Netzwerk erreichbar, in dem der Bot läuft:",
            "Reachable only from the network in which the bot is running:",
        ));
        for address in addresses {
            text.push_str(&format!("\n{address}"));
        }
    }
    if !open && !explained {
        text.push('\n');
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
    if cx.actor.admin {
        buttons.push(button(
            "wm:s:ask-website:0",
            cx.t("Einstellungen der Webseite", "Website settings"),
            ButtonStyle::Secondary,
        ));
    }
    buttons.push(home_button(cx));
    View::new(text).buttons(buttons)
}

/// Players only need the address; administrators also learn what is missing.
fn internet_text(cx: &Context, address: &str, state: InternetState) -> String {
    let admin = cx.actor.admin;
    match state {
        InternetState::Ready if admin => format!(
            "{address}\n{}",
            cx.t(
                "Aus dem Internet erreichbar. Einstellungen und andere Aufgaben von Administratoren gibt es dort nicht, nur hier und im lokalen Netzwerk.",
                "Reachable from the internet. Settings and other tasks of administrators are not available there, only here and in the local network.",
            )
        ),
        InternetState::Ready => address.to_owned(),
        InternetState::Failed(problem) if admin => {
            let (de, en) = problem.texts();
            format!("{address} ⚠️\n{}", cx.t(de, en))
        }
        _ => format!(
            "{address}: {}",
            cx.t("noch nicht erreichbar", "not reachable yet")
        ),
    }
}
