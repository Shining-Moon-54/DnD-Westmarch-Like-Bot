//! Pages for direct trading.
use super::{
    characters::{chosen, home_button, unknown},
    economy::{character_field, needs_character, optional_number, parse_stack, stack_text},
    ui::{
        button, field, line, menu, option, parse_number, server_menu, Context, Form, Input, Reply,
        View,
    },
};
use anyhow::Result;
use twilight_model::channel::message::component::{ButtonStyle, SelectMenuType};
use westmarch_core::trade::{after_fee, Trade};

/// Buttons and forms, `wm:t:<action>:<trade>`.
pub fn handle(cx: &Context, action: &str, id: u64, input: &Input) -> Result<Reply> {
    let (guild, actor) = (cx.guild, &cx.actor);
    let page = |trade: Trade| Ok(Reply::Show(details(cx, &trade)?));
    match action {
        "list" => list(cx).map(Reply::Show),
        "pick" => page(guild.trade(actor, chosen(input)?)?),
        "new" => Ok(Reply::Ask(offer_form(cx)?)),
        "create" => {
            let character = optional_number(input, "character")?;
            let to = parse_number(input.text("person"))?;
            let give = parse_stack(cx, input.text("give"))?;
            let want = match input.text("want") {
                "" => None,
                text => Some(parse_stack(cx, text)?),
            };
            page(guild.offer_trade(actor, character, to, give, want)?)
        }
        "ask-accept" => accept_form(cx, &guild.trade(actor, id)?),
        "accept" => {
            guild.accept_trade(actor, id, optional_number(input, "character")?)?;
            finished(cx, "✅ Angenommen!", "✅ Accepted!")
        }
        "end" => {
            guild.end_trade(actor, id)?;
            finished(cx, "Das Angebot ist beendet.", "The offer has ended.")
        }
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

fn finished(cx: &Context, de: &str, en: &str) -> Result<Reply> {
    let mut view = list(cx)?;
    view.text = format!("{}\n\n{}", cx.t(de, en), view.text);
    Ok(Reply::Show(view))
}

fn list(cx: &Context) -> Result<View> {
    let mut view = View::new(cx.t("**Handel**", "**Trading**"));
    let mut options = Vec::new();
    for trade in cx.guild.trades(&cx.actor)? {
        let give = stack_text(cx, trade.give)?;
        let (sign, person) = if trade.to == cx.actor.user {
            (cx.t("📥 Von", "📥 From"), trade.from.user)
        } else {
            (cx.t("📤 An", "📤 To"), trade.to)
        };
        view.text.push_str(&format!("\n{sign} <@{person}>: {give}"));
        options.push(option(&give, sign, trade.id.to_string()));
    }
    if options.is_empty() {
        view.text
            .push_str(cx.t("\nKeine offenen Angebote.", "\nNo open offers."));
    } else {
        // Offers to and from the person are limited to 25 altogether.
        let placeholder = cx.t("Angebot öffnen …", "Open an offer …");
        view = view.row(menu("wm:t:pick:0", placeholder, options));
    }
    Ok(view.buttons(vec![
        button(
            "wm:t:new:0",
            cx.t("Handel anbieten", "Offer a trade"),
            ButtonStyle::Primary,
        ),
        home_button(cx),
    ]))
}

fn details(cx: &Context, trade: &Trade) -> Result<View> {
    let fee = trade.fee_percent;
    // Each side sees what really arrives.
    let (give, want) = (trade.give, trade.want);
    let want_text = |arrives: bool| match want {
        Some(want) if arrives => stack_text(cx, after_fee(want, fee)),
        Some(want) => stack_text(cx, want),
        None => Ok(cx
            .t("nichts, es ist ein Geschenk", "nothing, it is a gift")
            .into()),
    };
    let mine = trade.from.user == cx.actor.user;
    let (pay, get) = if mine {
        (stack_text(cx, give)?, want_text(true)?)
    } else {
        (want_text(false)?, stack_text(cx, after_fee(give, fee))?)
    };
    let text = cx
        .t(
            "**Handel** <@{from}> → <@{to}>\nDu gibst: {pay}\nDu bekommst: {get}\nGültig bis <t:{end}:f>",
            "**Trade** <@{from}> → <@{to}>\nYou give: {pay}\nYou get: {get}\nValid until <t:{end}:f>",
        )
        .replace("{from}", &trade.from.user.to_string())
        .replace("{to}", &trade.to.to_string())
        .replace("{end}", &trade.expires.to_string())
        .replace("{pay}", &pay)
        .replace("{get}", &get);
    let mut buttons = Vec::new();
    if trade.to == cx.actor.user {
        buttons.push(button(
            format!("wm:t:ask-accept:{}", trade.id),
            cx.t("Annehmen", "Accept"),
            ButtonStyle::Success,
        ));
    }
    let end = if mine {
        cx.t("Zurückziehen", "Withdraw")
    } else {
        cx.t("Ablehnen", "Decline")
    };
    let id = format!("wm:t:end:{}", trade.id);
    buttons.push(button(id, end, ButtonStyle::Danger));
    buttons.push(button(
        "wm:t:list:0",
        cx.t("Zurück", "Back"),
        ButtonStyle::Secondary,
    ));
    Ok(View::new(text).buttons(buttons))
}

fn offer_form(cx: &Context) -> Result<Form> {
    let mut person = server_menu(
        "person",
        cx.t("Person wählen", "Choose a person"),
        SelectMenuType::User,
        None,
    );
    person.min_values = Some(1);
    let mut fields = vec![field(cx.t("Mit wem?", "With whom?"), "", person)];
    fields.extend(character_field(cx)?);
    fields.push(field(
        cx.t("Du gibst", "You give"),
        cx.t(
            "Menge und genauer Name, z. B. „2 Heiltrank“",
            "Amount and exact name, e.g. \"2 Healing Potion\"",
        ),
        line("give", "", true, 100),
    ));
    fields.push(field(
        cx.t("Du möchtest", "You want"),
        cx.t(
            "Zum Beispiel „50 Gold“. Leer lassen zum Verschenken.",
            "For example \"50 Gold\". Leave empty for a gift.",
        ),
        line("want", "", false, 100),
    ));
    Ok(Form {
        id: "wm:t:create:0".into(),
        title: cx.t("Handel anbieten", "Offer a trade").into(),
        fields,
    })
}

/// Ask for the character, or accept at once if none is needed.
fn accept_form(cx: &Context, trade: &Trade) -> Result<Reply> {
    let goods = [Some(trade.give), trade.want];
    if !needs_character(cx, goods.into_iter().flatten().map(|s| s.good))? {
        return handle(cx, "accept", trade.id, &Input::default());
    }
    let Some(character) = character_field(cx)? else {
        let text = cx.t(
            "Dafür brauchst du einen freigegebenen Charakter.",
            "You need an approved character for this.",
        );
        return Ok(Reply::Say(text.into()));
    };
    Ok(Reply::Ask(Form {
        id: format!("wm:t:accept:{}", trade.id),
        title: cx.t("Handel annehmen", "Accept trade").into(),
        fields: vec![character],
    }))
}
