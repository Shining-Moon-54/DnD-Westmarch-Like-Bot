//! Pages for the auction house.
use super::{
    characters::{chosen, home_button, unknown},
    economy::{character_field, needs_character, optional_number, parse_stack, stack_text},
    ui::{button, field, line, menu, option, shorten, Context, Form, Input, Reply, View},
};
use anyhow::Result;
use twilight_model::channel::message::component::ButtonStyle;
use westmarch_core::{
    auctions::{Auction, NewAuction},
    economy::{Currency, Good},
    guild::refusal,
    settings::Right,
};

/// Bids listed on the page of an auction.
const SHOWN_BIDS: usize = 5;

/// Buttons and forms, `wm:a:<action>:<auction or page>:<search>`.
pub fn handle(cx: &Context, action: &str, id: u64, search: &str, input: &Input) -> Result<Reply> {
    let (guild, actor) = (cx.guild, &cx.actor);
    let page = |auction: Auction| Ok(Reply::Show(details(cx, &auction)?));
    match action {
        "list" => list(cx, usize::try_from(id)?, search).map(Reply::Show),
        "ask-search" => Ok(Reply::Ask(Form {
            id: "wm:a:search:0".into(),
            title: cx.t("Auktionen durchsuchen", "Search auctions").into(),
            fields: vec![field(
                cx.t("Name des Gegenstands", "Name of the item"),
                "",
                line("search", "", false, 60),
            )],
        })),
        "search" => {
            // The search becomes part of button IDs, which are short.
            let search: String = input.text("search").chars().take(60).collect();
            list(cx, 0, &search).map(Reply::Show)
        }
        "pick" => page(guild.auction(chosen(input)?)?),
        "show" => page(guild.auction(id)?),
        "new" => Ok(Reply::Ask(new_form(cx)?)),
        "create" => {
            let new = read_new_form(cx, input)?;
            let character = optional_number(input, "character")?;
            page(guild.start_auction(actor, character, new)?)
        }
        "ask-bid" => bid_form(cx, &guild.auction(id)?),
        "bid" => {
            let currency = guild.currency(guild.auction(id)?.currency)?;
            let amount = currency.parse(input.text("amount"))?;
            let character = optional_number(input, "character")?;
            match guild.bid(actor, id, character, amount)? {
                Some(auction) => page(auction),
                None => {
                    let mut view = list(cx, 0, "")?;
                    let bought = cx.t("✅ Sofort gekauft!", "✅ Bought at once!");
                    view.text = format!("{bought}\n\n{}", view.text);
                    Ok(Reply::Show(view))
                }
            }
        }
        "cancel" => {
            guild.cancel_auction(actor, id)?;
            list(cx, 0, "").map(Reply::Show)
        }
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

fn title(auction: &Auction) -> String {
    format!("{} × {}", auction.goods.amount, auction.name)
}

/// Current price: the highest bid, or the start price.
fn price(auction: &Auction, currency: &Currency) -> String {
    let amount = auction.highest().map_or(auction.start_price, |b| b.amount);
    currency.format(amount)
}

fn list(cx: &Context, page: usize, search: &str) -> Result<View> {
    let mut auctions = cx.guild.auctions()?;
    let wanted = search.to_lowercase();
    auctions.retain(|a| a.name.to_lowercase().contains(&wanted));
    let currencies = cx.guild.currencies()?;
    let mut view = View::new(cx.t("**Auktionshaus**", "**Auction house**"));
    if !search.is_empty() {
        view.text.push_str(&format!(" · „{search}“"));
    }
    let (shown, mut buttons) = cx.page(&auctions, page, |p| format!("wm:a:list:{p}:{search}"));
    let mut options = Vec::new();
    for auction in shown {
        let currency = currencies.iter().find(|c| c.id == auction.currency);
        let price = currency.map_or(String::new(), |c| price(auction, c));
        let (title, ends) = (title(auction), auction.ends);
        view.text
            .push_str(&format!("\n• {title} · {price} · <t:{ends}:R>"));
        options.push(option(&title, &price, auction.id.to_string()));
    }
    if options.is_empty() {
        view.text
            .push_str(cx.t("\nKeine Auktionen.", "\nNo auctions."));
    } else {
        let placeholder = cx.t("Auktion öffnen …", "Open an auction …");
        view = view.row(menu("wm:a:pick:0", placeholder, options));
    }
    buttons.push(button(
        "wm:a:new:0",
        cx.t("Versteigern", "Start an auction"),
        ButtonStyle::Primary,
    ));
    buttons.push(button(
        "wm:a:ask-search:0",
        cx.t("Suchen", "Search"),
        ButtonStyle::Secondary,
    ));
    buttons.push(home_button(cx));
    Ok(view.buttons(buttons))
}

fn details(cx: &Context, auction: &Auction) -> Result<View> {
    let currency = cx.guild.currency(auction.currency)?;
    let mut text = format!(
        "**{}** · <@{}>\n{}: <t:{}:f>\n{}: {}",
        stack_text(cx, auction.goods)?,
        auction.seller.user,
        cx.t("Endet", "Ends"),
        auction.ends,
        cx.t("Nächstes Gebot ab", "Next bid from"),
        currency.format(auction.minimum(&cx.settings))
    );
    if let Some(buyout) = auction.buyout {
        let label = cx.t("Sofortkauf", "Buyout");
        text.push_str(&format!("\n{label}: {}", currency.format(buyout)));
    }
    let own = auction.seller.user == cx.actor.user;
    if own && auction.fee_percent > 0 {
        let label = cx.t("Gebühr beim Verkauf", "Fee when sold");
        text.push_str(&format!("\n{label}: {} %", auction.fee_percent));
    }
    if !auction.bids.is_empty() {
        text.push_str(cx.t("\n\n**Gebote**", "\n\n**Bids**"));
        for bid in auction.bids.iter().rev().take(SHOWN_BIDS) {
            let amount = currency.format(bid.amount);
            let (user, time) = (bid.by.user, bid.time);
            text.push_str(&format!("\n• {amount} · <@{user}> · <t:{time}:R>"));
        }
    }
    let mut buttons = Vec::new();
    if !own || cx.settings.auction_own_account {
        buttons.push(button(
            format!("wm:a:ask-bid:{}", auction.id),
            cx.t("Bieten", "Bid"),
            ButtonStyle::Success,
        ));
    }
    if own && auction.bids.is_empty() || cx.may(Right::CancelAuctions) {
        buttons.push(button(
            format!("wm:a:cancel:{}", auction.id),
            cx.t("Abbrechen", "Cancel auction"),
            ButtonStyle::Danger,
        ));
    }
    buttons.push(button(
        "wm:a:list:0",
        cx.t("Zurück", "Back"),
        ButtonStyle::Secondary,
    ));
    Ok(View::new(text).buttons(buttons))
}

fn new_form(cx: &Context) -> Result<Form> {
    let mut fields: Vec<_> = character_field(cx)?.into_iter().collect();
    let longest = cx.settings.auction_max_hours;
    let hours = format!("1 {} {longest}", cx.t("bis", "to"));
    fields.extend([
        field(
            cx.t("Was versteigerst du?", "What do you auction?"),
            cx.t(
                "Menge und genauer Name, z. B. „2 Heiltrank“",
                "Amount and exact name, e.g. \"2 Healing Potion\"",
            ),
            line("goods", "", true, 100),
        ),
        field(
            cx.t("Startpreis", "Start price"),
            cx.t(
                "Mit Währung, z. B. „50 Gold“",
                "With currency, e.g. \"50 Gold\"",
            ),
            line("price", "", true, 100),
        ),
        field(
            cx.t("Sofortkauf", "Buyout"),
            cx.t(
                "Nur der Betrag; leer lassen für keinen",
                "Only the amount; leave empty for none",
            ),
            line("buyout", "", false, 12),
        ),
        field(
            cx.t("Dauer in Stunden", "Duration in hours"),
            &hours,
            line("hours", longest.min(72).to_string(), true, 4),
        ),
    ]);
    Ok(Form {
        id: "wm:a:create:0".into(),
        title: cx.t("Auktion", "Auction").into(),
        fields,
    })
}

fn read_new_form(cx: &Context, input: &Input) -> Result<NewAuction> {
    let price = parse_stack(cx, input.text("price"))?;
    let Good::Currency(currency) = price.good else {
        return Err(refusal(
            "Der Startpreis braucht eine Währung, z. B. „50 Gold“.",
            "The start price needs a currency, e.g. \"50 Gold\".",
        ));
    };
    let buyout = match input.text("buyout") {
        "" => None,
        text => Some(cx.guild.currency(currency)?.parse(text)?),
    };
    Ok(NewAuction {
        goods: parse_stack(cx, input.text("goods"))?,
        currency,
        start_price: price.amount,
        buyout,
        hours: input.number("hours")?,
    })
}

fn bid_form(cx: &Context, auction: &Auction) -> Result<Reply> {
    let currency = cx.guild.currency(auction.currency)?;
    let mut fields = Vec::new();
    if needs_character(cx, [auction.goods.good, Good::Currency(currency.id)])? {
        let Some(character) = character_field(cx)? else {
            let text = cx.t(
                "Dafür brauchst du einen freigegebenen Charakter.",
                "You need an approved character for this.",
            );
            return Ok(Reply::Say(text.into()));
        };
        fields.push(character);
    }
    let hint = match auction.buyout {
        Some(price) => format!(
            "{} {}",
            cx.t("Sofortkauf ab", "Bought at once from"),
            currency.format(price)
        ),
        None => currency.name.clone(),
    };
    let minimum = auction.minimum(&cx.settings);
    fields.push(field(
        cx.t("Dein Gebot", "Your bid"),
        &shorten(&hint),
        line("amount", currency.format_number(minimum), true, 12),
    ));
    Ok(Reply::Ask(Form {
        id: format!("wm:a:bid:{}", auction.id),
        title: cx.t("Bieten", "Bid").into(),
        fields,
    }))
}
