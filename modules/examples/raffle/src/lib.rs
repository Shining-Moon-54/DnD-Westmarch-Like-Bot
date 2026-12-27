//! Example module: players buy tickets, and later one ticket wins the pot.
//!
//! It shows currencies, a timer, a public post and random numbers.
use serde::{Deserialize, Serialize};
use westmarch_module::{
    currencies, delete, get, give, module, post, random, set, set_timer, take, Answer, Choice,
    Currency, Field, Form, Good, Page, Request, Scope, Style,
};

module!("module.toml", answer);

const MAX_TICKETS: usize = 1000;
const MAX_HOURS: i64 = 24 * 30;

#[derive(Serialize, Deserialize)]
struct Raffle {
    currency: u64,
    /// Price of one ticket.
    price: u64,
    end: i64,
    /// Who has bought each ticket.
    tickets: Vec<String>,
}

fn answer(request: Request) -> Result<Answer, String> {
    // NOTE: `draw` belongs to the timer. Without this check, anybody could end
    // the raffle early.
    if request.timer {
        return draw(&request);
    }
    match request
        .action
        .split_once(':')
        .unwrap_or((&request.action, ""))
    {
        ("choose", _) => Ok(form(&request, request.choice())),
        ("start", currency) => start(&request, currency),
        ("buy", price) => buy(&request, price),
        _ => overview(&request),
    }
}

/// Currencies of characters would need a choice of the character as well.
fn usable() -> Result<Vec<Currency>, String> {
    let mut all = currencies()?;
    all.retain(|c| c.scope == Scope::Account && !c.dm_only);
    Ok(all)
}

fn overview(request: &Request) -> Result<Answer, String> {
    let title = request.t("Tombola", "Raffle");
    let all = usable()?;
    let Some(raffle) = get::<Raffle>("raffle")? else {
        let text = request.t("Gerade läuft keine.", "There is none at the moment.");
        let mut page = Page::new(format!("**{title}**\n{text}"));
        if request.person.moderator {
            let options = all.iter().map(|c| Choice {
                value: c.id.to_string(),
                label: c.name.clone(),
                description: String::new(),
            });
            let label = request.t("Starten mit …", "Start with …");
            page = page.menu("choose", label, options);
        }
        return Ok(page.into());
    };
    let Some(currency) = all.iter().find(|c| c.id == raffle.currency) else {
        let text = "Die Währung ist ausgeschaltet.";
        return Ok(Answer::Message(
            request.t(text, "The currency is switched off.").into(),
        ));
    };
    let mine = raffle.tickets.iter().filter(|t| **t == request.person.id);
    let text = format!(
        "**{title}**\n{}: {}\n{}: {}\n{}: <t:{}:R>",
        request.t("Im Topf", "In the pot"),
        currency.format(raffle.price * raffle.tickets.len() as u64),
        request.t("Deine Lose", "Your tickets"),
        mine.count(),
        request.t("Ziehung", "Draw"),
        raffle.end
    );
    let label = format!(
        "{} ({})",
        request.t("Los kaufen", "Buy a ticket"),
        currency.format(raffle.price)
    );
    // The button contains the price that the person has seen, see `buy`.
    let id = format!("buy:{}", raffle.price);
    Ok(Page::new(text).button(id, &label, Style::Success).into())
}

fn form(request: &Request, currency: &str) -> Answer {
    let number = |id: &str, label: &str, value: &str| Field {
        id: id.into(),
        label: label.into(),
        value: value.into(),
        ..Field::default()
    };
    let title = request.t("Neue Tombola", "New raffle");
    let price = request.t(
        "Preis in der kleinsten Einheit",
        "Price in the smallest unit",
    );
    let hours = request.t("Ziehung in Stunden", "Draw in hours");
    Form::new(&format!("start:{currency}"), title)
        .field(number("price", price, "1"))
        .field(number("hours", hours, "24"))
        .into()
}

fn start(request: &Request, currency: &str) -> Result<Answer, String> {
    if !request.person.moderator || get::<Raffle>("raffle")?.is_some() {
        return overview(request);
    }
    let currency = usable()?.into_iter().find(|c| c.id.to_string() == currency);
    let price = request.field("price").parse().ok();
    let price = price.filter(|price| (1..=1_000_000).contains(price));
    let hours = request.field("hours").parse().ok();
    let hours = hours.filter(|hours| (1..=MAX_HOURS).contains(hours));
    let (Some(currency), Some(price), Some(hours)) = (currency, price, hours) else {
        let text = "Bitte ganze Zahlen eingeben, höchstens 720 Stunden.";
        let text = request.t(text, "Please enter whole numbers, at most 720 hours.");
        return Ok(Answer::Message(text.into()));
    };
    let raffle = Raffle {
        currency: currency.id,
        price,
        end: request.time + hours * 60 * 60,
        tickets: Vec::new(),
    };
    set_timer("draw", raffle.end)?;
    set("raffle", raffle)?;
    overview(request)
}

fn buy(request: &Request, price: &str) -> Result<Answer, String> {
    let Some(mut raffle) = get::<Raffle>("raffle")? else {
        return overview(request);
    };
    // NOTE: An old page may show another price. Nobody pays more than expected.
    if raffle.price.to_string() != price {
        return overview(request);
    }
    if raffle.tickets.len() >= MAX_TICKETS {
        let text = request.t("Alle Lose sind verkauft.", "All tickets are sold.");
        return Ok(Answer::Message(text.into()));
    }
    let note = request.t("Los", "ticket");
    if !take(None, Good::Currency(raffle.currency), raffle.price, note)? {
        let text = request.t("Dafür reicht es nicht.", "You do not have enough.");
        return Ok(Answer::Message(text.into()));
    }
    raffle.tickets.push(request.person.id.clone());
    set("raffle", raffle)?;
    overview(request)
}

/// If anything fails here, nothing is saved, and the bot tries it again later.
fn draw(request: &Request) -> Result<Answer, String> {
    let Some(raffle) = get::<Raffle>("raffle")? else {
        return Ok(Answer::Message("-".into()));
    };
    delete("raffle")?;
    if !raffle.tickets.is_empty() {
        let winner = &raffle.tickets[random(raffle.tickets.len() as u32)? as usize];
        let pot = raffle.price * raffle.tickets.len() as u64;
        let note = request.t("Gewinn", "prize");
        give(winner, None, Good::Currency(raffle.currency), pot, note)?;
        let all = currencies()?;
        let currency = all.iter().find(|c| c.id == raffle.currency);
        let pot = currency.map_or_else(|| pot.to_string(), |c| c.format(pot));
        let text = request.t("gewinnt die Tombola", "wins the raffle");
        // Without a channel, the winner still finds the prize in their history.
        let _ = post(&format!("<@{winner}> {text}: {pot}"));
    }
    Ok(Answer::Message("-".into()))
}
