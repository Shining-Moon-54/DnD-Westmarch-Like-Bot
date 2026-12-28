//! Pages for balances, exchange and currencies.
use super::{
    characters::{chosen, home_button, unknown},
    ui::{
        button, field, line, menu, multi_menu, option, parse_number, shorten, Context, Form, Input,
        Reply, View,
    },
};
use anyhow::Result;
use twilight_model::channel::message::component::{ButtonStyle, Component};
use westmarch_core::{
    characters::CharacterStatus,
    economy::{
        Currency, Exchange, ExchangeRule, Good, Goods, MoveReason, Owner, Quote, Scope, Stack,
    },
    guild::refusal,
    settings::{Feature, Reward},
};

/// Buttons and forms, `wm:e:<action>:<currency, rule or character>:<rest>`.
pub fn handle(cx: &Context, action: &str, id: u64, rest: &str, input: &Input) -> Result<Reply> {
    let (guild, actor) = (cx.guild, &cx.actor);
    let currency_page = |currency: Currency| Ok(Reply::Show(currency_details(cx, &currency)));
    let rule_page = |exchange: Exchange| Ok(Reply::Show(rule_details(cx, &exchange)));
    // The core checks the permission for every change; this keeps useless
    // pages away from everyone else.
    let managing = matches!(
        action,
        "manage"
            | "currency"
            | "show-currency"
            | "new-currency"
            | "edit-currency"
            | "ask-rewards"
            | "rule"
            | "show-rule"
            | "new-rule"
            | "edit-rule"
            | "ask-slots"
            | "ask-market"
    );
    if managing && !actor.admin {
        let text = cx.t(
            "Währungen und Kurse legen nur Administratoren fest.",
            "Only administrators define currencies and rates.",
        );
        return Ok(Reply::Say(text.into()));
    }
    match action {
        "account" => account(cx).map(Reply::Show),
        "history" => history(cx).map(Reply::Show),
        "exchanges" => exchanges(cx).map(Reply::Show),
        "ask-exchange" => {
            let exchange = guild.exchange_rule(chosen(input)?)?;
            let title = cx.t("Wie oft?", "How many times?");
            let hint = rate(cx, &exchange);
            let id = format!("wm:e:quote:{}", exchange.rule.id);
            order_form(cx, id, exchange.needs_character(), title, &hint)
        }
        "quote" => {
            let order = Order::from_form(input)?;
            preview(cx, id, order).map(Reply::Show)
        }
        "exchange" => {
            let (order, quote) = Order::from_button(rest)?;
            guild.exchange(actor, id, order.character, order.count, quote)?;
            account(cx).map(Reply::Show)
        }

        "manage" => manage(cx).map(Reply::Show),
        "currency" => currency_page(guild.currency(chosen(input)?)?),
        "show-currency" => currency_page(guild.currency(id)?),
        "new-currency" => Ok(Reply::Ask(currency_form(cx, None))),
        "edit-currency" => Ok(Reply::Ask(currency_form(cx, Some(&guild.currency(id)?)))),
        "save-currency" => {
            let old = (id > 0).then(|| guild.currency(id)).transpose()?;
            let currency = read_currency_form(old, input)?;
            currency_page(guild.save_currency(actor, currency)?)
        }
        "ask-rewards" => Ok(Reply::Ask(reward_form(cx, &guild.currency(id)?))),
        "rewards" => {
            let mut currency = guild.currency(id)?;
            let amount = |field| currency.parse(input.text(field));
            let player = Reward {
                per_quest: amount("player-quest")?,
                per_hour: amount("player-hour")?,
            };
            let dm = Reward {
                per_quest: amount("dm-quest")?,
                per_hour: amount("dm-hour")?,
            };
            (currency.player_reward, currency.dm_reward) = (player, dm);
            currency_page(guild.save_currency(actor, currency)?)
        }
        "switch-currency" => {
            let mut currency = guild.currency(id)?;
            currency.active = rest == "on";
            currency_page(guild.save_currency(actor, currency)?)
        }

        "rule" => rule_page(guild.exchange_rule(chosen(input)?)?),
        "show-rule" => rule_page(guild.exchange_rule(id)?),
        "new-rule" => new_rule_form(cx),
        "create-rule" => {
            let from = guild.currency(input.number("from")?)?;
            let to = guild.currency(input.number("to")?)?;
            let rule = ExchangeRule {
                id: 0,
                from: from.id,
                to: to.id,
                give: from.parse(input.text("give"))?,
                get: to.parse(input.text("get"))?,
                get_per_level: 0,
                fee: 0,
                min_level: None,
                active: true,
            };
            rule_page(guild.save_exchange_rule(actor, rule)?)
        }
        "edit-rule" => Ok(Reply::Ask(rule_form(cx, &guild.exchange_rule(id)?))),
        "save-rule" => {
            let Exchange { rule, from, to } = guild.exchange_rule(id)?;
            let rule = ExchangeRule {
                give: from.parse(input.text("give"))?,
                get: to.parse(input.text("get"))?,
                get_per_level: to.parse(input.text("level"))?,
                fee: from.parse(input.text("fee"))?,
                min_level: optional_number(input, "min")?,
                ..rule
            };
            rule_page(guild.save_exchange_rule(actor, rule)?)
        }
        "switch-rule" => {
            let mut rule = guild.exchange_rule(id)?.rule;
            rule.active = rest == "on";
            rule_page(guild.save_exchange_rule(actor, rule)?)
        }

        "ask-slots" => Ok(Reply::Ask(slot_form(cx))),
        "slots" => {
            let slots = optional_number(input, "slots")?;
            guild.configure(actor, |settings| {
                settings.character_slots = slots;
                Ok(())
            })?;
            manage(cx).map(Reply::Show)
        }

        "ask-market" => Ok(Reply::Ask(market_form(cx))),
        "market" => {
            guild.configure(actor, |settings| {
                let on = |id: &str| input.choices("own").iter().any(|v| v == id);
                settings.trade_own_account = on("trade");
                settings.auction_own_account = on("auction");
                settings.trade_fee_percent = input.number("trade-fee")?;
                settings.auction_fee_percent = input.number("auction-fee")?;
                settings.auction_step_percent = input.number("step")?;
                settings.auction_max_hours = input.number("hours")?;
                Ok(())
            })?;
            manage(cx).map(Reply::Show)
        }

        "ask-correct" => Ok(Reply::Ask(correction_form(cx, id))),
        "correct" => correct(cx, id, input).map(Reply::Say),
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

/// A number, or `None` for an empty field.
pub fn optional_number<T: std::str::FromStr>(input: &Input, id: &str) -> Result<Option<T>> {
    match input.text(id) {
        "" => Ok(None),
        text => parse_number(text).map(Some),
    }
}

/// What a person wants to exchange or buy: for whom, and how many.
#[derive(Clone, Copy)]
pub struct Order {
    pub character: Option<u64>,
    pub count: u64,
}

impl Order {
    pub fn from_form(input: &Input) -> Result<Self> {
        Ok(Self {
            character: optional_number(input, "character")?,
            count: input.number("count")?,
        })
    }

    /// Everything the confirmation has to repeat, for the ID of its button.
    /// NOTE: The core compares all of it with the current state, so changing
    /// the numbers achieves nothing.
    pub fn for_button(self, quote: Quote) -> String {
        let character = self.character.unwrap_or(0);
        format!(
            "{character}-{}-{}-{}-{}",
            self.count, quote.pay, quote.receive, quote.balance
        )
    }

    pub fn from_button(text: &str) -> Result<(Self, Quote)> {
        let numbers: Result<Vec<u64>> = text.split('-').map(parse_number).collect();
        let [character, count, pay, receive, balance] = numbers?[..] else {
            return Err(refusal(
                "Bitte noch einmal beginnen.",
                "Please start again.",
            ));
        };
        let order = Self {
            character: (character > 0).then_some(character),
            count,
        };
        let quote = Quote {
            pay,
            receive,
            balance,
        };
        Ok((order, quote))
    }
}

/// Form for an order. Says so if the person has no suitable character.
pub fn order_form(
    cx: &Context,
    id: String,
    needs_character: bool,
    count_label: &str,
    hint: &str,
) -> Result<Reply> {
    let mut fields = Vec::new();
    if needs_character {
        let Some(character) = character_field(cx)? else {
            let text = cx.t(
                "Dafür brauchst du einen freigegebenen Charakter.",
                "You need an approved character for this.",
            );
            return Ok(Reply::Say(text.into()));
        };
        fields.push(character);
    }
    let hint = shorten(hint);
    fields.push(field(count_label, &hint, line("count", "1", true, 4)));
    Ok(Reply::Ask(Form {
        id,
        title: cx.t("Auswahl", "Selection").into(),
        fields,
    }))
}

/// Choice of an approved own character, or `None` if there is none.
pub fn character_field(cx: &Context) -> Result<Option<Component>> {
    let mut characters = cx.guild.own_characters(&cx.actor)?;
    characters.retain(|c| c.status == CharacterStatus::Approved);
    let options: Vec<_> = characters
        .iter()
        .map(|c| {
            let about = format!("Level {} · {}", c.level, c.classes);
            option(&c.name, &about, c.id.to_string())
        })
        .collect();
    let label = cx.t("Charakter", "Character");
    let placeholder = cx.t("Charakter wählen", "Choose a character");
    Ok((!options.is_empty()).then(|| field(label, "", menu("character", placeholder, options))))
}

fn scope_of(cx: &Context, good: Good) -> Result<Scope> {
    Ok(match good {
        Good::Currency(id) => cx.guild.currency(id)?.scope,
        Good::Item(id) => cx.guild.item(id)?.scope,
        Good::Slot => Scope::Account,
    })
}

/// Whether one of the goods belongs to characters.
pub fn needs_character(cx: &Context, goods: impl IntoIterator<Item = Good>) -> Result<bool> {
    for good in goods {
        if scope_of(cx, good)? == Scope::Character {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `5 GP` or `2 × Healing Potion`.
pub fn stack_text(cx: &Context, stack: Stack) -> Result<String> {
    let amount = stack.amount;
    Ok(match stack.good {
        Good::Currency(id) => cx.guild.currency(id)?.format(amount),
        Good::Item(id) => format!("{amount} × {}", cx.guild.item(id)?.text.name),
        Good::Slot => format!("{amount} × {}", slot_name(cx)),
    })
}

/// Understand `2 Healing Potion`, `2 × Healing Potion` or `12.5 Gold`.
pub fn parse_stack(cx: &Context, text: &str) -> Result<Stack> {
    let text = text.trim();
    let (number, name) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let name = name.trim();
    let name = ["× ", "x "]
        .iter()
        .find_map(|sign| name.strip_prefix(sign))
        .unwrap_or(name);
    if name.is_empty() {
        return Err(refusal(
            "Bitte Menge und Name eingeben, z. B. „2 Heiltrank“.",
            "Please enter amount and name, e.g. \"2 Healing Potion\".",
        ));
    }
    named_stack(cx, number, name)
}

/// Find a currency or an item by its exact name, ignoring upper case.
fn named_stack(cx: &Context, number: &str, name: &str) -> Result<Stack> {
    let typed = name.trim().to_lowercase();
    let same = |name: &str| name.to_lowercase() == typed;
    if let Some(currency) = cx.guild.currencies()?.iter().find(|c| same(&c.name)) {
        return Ok(Stack {
            good: Good::Currency(currency.id),
            amount: currency.parse(number)?,
        });
    }
    match cx.guild.items()?.iter().find(|i| same(&i.text.name)) {
        Some(item) => Ok(Stack {
            good: Good::Item(item.id),
            amount: parse_number(number)?,
        }),
        None => Err(refusal(
            format!(
                "„{}“ gibt es weder als Währung noch als Gegenstand.",
                shorten(name)
            ),
            format!(
                "There is neither a currency nor an item called \"{}\".",
                shorten(name)
            ),
        )),
    }
}

fn secondary(cx: &Context, id: &str, de: &str, en: &str) -> Component {
    button(id, cx.t(de, en), ButtonStyle::Secondary)
}

/// Lines with everything an owner has.
pub fn goods_text(cx: &Context, goods: &Goods) -> Result<String> {
    let mut text = String::new();
    if goods.is_empty() {
        return Ok(text);
    }
    let currencies = cx.guild.currencies()?;
    for currency in &currencies {
        if let Some(amount) = goods.currencies.get(&currency.id) {
            let amount = currency.format(*amount);
            text.push_str(&format!("\n• {}: {amount}", currency.name));
        }
    }
    for (id, count) in &goods.items {
        let name = cx.guild.item(*id)?.text.name;
        text.push_str(&format!("\n• {count} × {name}"));
    }
    if goods.slots > 0 {
        let slots = cx.t("zusätzliche Charakterplätze", "additional character slots");
        text.push_str(&format!("\n• {} × {slots}", goods.slots));
    }
    Ok(text)
}

fn account(cx: &Context) -> Result<View> {
    let account = cx.guild.account(cx.actor.user)?;
    let mut text = cx.t("**Dein Konto**", "**Your account**").to_owned();
    text.push_str(&format!("\n• DM-XP: {}", account.dm_xp));
    text.push_str(&goods_text(cx, &account.goods)?);
    for character in cx.guild.own_characters(&cx.actor)? {
        let goods = goods_text(cx, &character.goods)?;
        if !goods.is_empty() {
            text.push_str(&format!("\n\n**{}**{goods}", character.name));
        }
    }
    let mut buttons = vec![
        button(
            "wm:e:exchanges:0",
            cx.t("Umtauschen", "Exchange"),
            ButtonStyle::Primary,
        ),
        secondary(cx, "wm:e:history:0", "Verlauf", "History"),
    ];
    if cx.actor.admin {
        let (de, en) = ("Währungen verwalten", "Manage currencies");
        buttons.push(secondary(cx, "wm:e:manage:0", de, en));
    }
    buttons.push(secondary(
        cx,
        "wm:v:boundaries:0",
        "Spielgrenzen",
        "Safety boundaries",
    ));
    buttons.push(home_button(cx));
    Ok(View::new(text).buttons(buttons))
}

fn history(cx: &Context) -> Result<View> {
    let user = cx.actor.user;
    let currencies = cx.guild.currencies()?;
    let mut text = cx.t("**Verlauf**", "**History**").to_owned();
    for entry in cx.guild.movements(&cx.actor, user, 20)? {
        let sign = if entry.amount < 0 { '-' } else { '+' };
        let amount = entry.amount.unsigned_abs();
        let what = match entry.good {
            Good::Currency(id) => currencies
                .iter()
                .find(|c| c.id == id)
                .map_or_else(|| amount.to_string(), |c| c.format(amount)),
            Good::Item(id) => format!("{amount} × {}", cx.guild.item(id)?.text.name),
            Good::Slot => format!("{amount} × {}", slot_name(cx)),
        };
        let reason = match entry.reason {
            MoveReason::QuestReward => cx.t("Quest", "quest"),
            MoveReason::Exchange => cx.t("Umtausch", "exchange"),
            MoveReason::Purchase => cx.t("Kauf", "purchase"),
            MoveReason::Used => cx.t("Verbraucht", "used"),
            MoveReason::Correction => cx.t("Korrektur", "correction"),
            MoveReason::Trade => cx.t("Handel", "trade"),
            MoveReason::Auction => cx.t("Auktion", "auction"),
            MoveReason::Crafting => cx.t("Herstellung", "crafting"),
            MoveReason::Returned => cx.t("Zurück", "returned"),
            MoveReason::Module => cx.t("Modul", "module"),
        };
        text.push_str(&format!("\n<t:{}:d> {sign}{what} · {reason}", entry.time));
        if !entry.note.is_empty() {
            text.push_str(&format!(" · {}", entry.note));
        }
    }
    Ok(View::new(text).buttons(vec![secondary(cx, "wm:e:account:0", "Zurück", "Back")]))
}

pub fn slot_name(cx: &Context) -> &'static str {
    cx.lang().text("Charakterplatz", "Character slot")
}

/// `2 GP → 10 SP (+5 SP je Level), Gebühr 1 GP`
fn rate(cx: &Context, exchange: &Exchange) -> String {
    let Exchange { rule, from, to } = exchange;
    let mut text = format!("{} → {}", from.format(rule.give), to.format(rule.get));
    if rule.get_per_level > 0 {
        let more = to.format(rule.get_per_level);
        text.push_str(&format!(" (+{more} {})", cx.t("je Level", "per level")));
    }
    if rule.fee > 0 {
        let fee = from.format(rule.fee);
        text.push_str(&format!(", {} {fee}", cx.t("Gebühr", "fee")));
    }
    if let Some(level) = rule.min_level {
        text.push_str(&format!(", {} {level}", cx.t("ab Level", "from level")));
    }
    text
}

fn rule_menu(cx: &Context, id: &str, exchanges: &[Exchange]) -> Option<Component> {
    let options: Vec<_> = exchanges
        .iter()
        .map(|e| {
            let name = format!("{} → {}", e.from.name, e.to.name);
            option(&name, &rate(cx, e), e.rule.id.to_string())
        })
        .collect();
    let placeholder = cx.t("Umtausch wählen …", "Choose an exchange …");
    (!options.is_empty()).then(|| menu(id, placeholder, options).into())
}

fn exchanges(cx: &Context) -> Result<View> {
    let exchanges = cx.guild.exchanges(&cx.actor, false)?;
    let mut view = View::new(cx.t("**Umtauschen**", "**Exchange**"));
    match rule_menu(cx, "wm:e:ask-exchange:0", &exchanges) {
        Some(menu) => view = view.row(menu),
        None => view.text.push_str(cx.t(
            "\nZurzeit lässt sich nichts umtauschen.",
            "\nThere is nothing to exchange at the moment.",
        )),
    }
    Ok(view.buttons(vec![secondary(cx, "wm:e:account:0", "Zurück", "Back")]))
}

fn preview(cx: &Context, id: u64, order: Order) -> Result<View> {
    let exchange = cx.guild.exchange_rule(id)?;
    let (character, count) = (order.character, order.count);
    let quote = cx.guild.quote_exchange(&cx.actor, id, character, count)?;
    let receiver = match (exchange.to.scope, character) {
        (Scope::Character, Some(id)) => cx.guild.own_character(&cx.actor, id)?.name,
        _ => cx.t("dein Konto", "your account").into(),
    };
    let text = cx
        .t(
            "**Umtausch bestätigen**\nDu gibst: {pay}\nDu bekommst: {get} für {receiver}\nDein Guthaben: {balance}",
            "**Confirm exchange**\nYou give: {pay}\nYou get: {get} for {receiver}\nYour balance: {balance}",
        )
        .replace("{pay}", &exchange.from.format(quote.pay))
        .replace("{get}", &exchange.to.format(quote.receive))
        .replace("{balance}", &exchange.from.format(quote.balance))
        .replace("{receiver}", &receiver);
    let confirm = format!("wm:e:exchange:{id}:{}", order.for_button(quote));
    Ok(View::new(text).buttons(confirm_buttons(cx, quote, confirm, "wm:e:exchanges:0")))
}

/// Confirm or go back. Without enough balance there is nothing to confirm.
pub fn confirm_buttons(cx: &Context, quote: Quote, confirm: String, back: &str) -> Vec<Component> {
    let mut buttons = Vec::new();
    if quote.pay <= quote.balance {
        let label = cx.t("Bestätigen", "Confirm");
        buttons.push(button(confirm, label, ButtonStyle::Success));
    } else {
        // A button without function explains more than a missing one.
        buttons.push(button(
            back,
            cx.t("Guthaben reicht nicht", "Not enough balance"),
            ButtonStyle::Danger,
        ));
    }
    if quote.pay <= quote.balance {
        buttons.push(secondary(cx, back, "Abbrechen", "Cancel"));
    }
    buttons
}

fn manage(cx: &Context) -> Result<View> {
    let currencies = cx.guild.currencies()?;
    let slots = cx.guild.settings().character_slots;
    let mut view = View::new(format!(
        "{}\n{}: {}",
        cx.t(
            "**Währungen und Umtausch**\nNamen, Belohnungen und Kurse bestimmst nur du. Einen Umtausch gibt es nur in der angelegten Richtung.",
            "**Currencies and exchange**\nOnly you decide about names, rewards and rates. Exchanges work only in the direction you create.",
        ),
        cx.t("Charaktere je Person", "Characters per person"),
        slots.map_or_else(|| "25".into(), |s| s.to_string()),
    ));
    let options: Vec<_> = currencies
        .iter()
        .map(|c| option(&c.name, state(cx, c.active), c.id.to_string()))
        .collect();
    let mut buttons = vec![button(
        "wm:e:new-currency:0",
        cx.t("Neue Währung", "New currency"),
        ButtonStyle::Primary,
    )];
    if currencies.len() >= 2 {
        let (de, en) = ("Neuer Umtausch", "New exchange");
        buttons.push(secondary(cx, "wm:e:new-rule:0", de, en));
    }
    if !options.is_empty() {
        let placeholder = cx.t("Währung öffnen …", "Open a currency …");
        view = view.row(menu("wm:e:currency:0", placeholder, options));
    }
    let rules = cx.guild.exchanges(&cx.actor, true)?;
    if let Some(menu) = rule_menu(cx, "wm:e:rule:0", &rules) {
        view = view.row(menu);
    }
    let (de, en) = ("Charakterplätze", "Character slots");
    buttons.push(secondary(cx, "wm:e:ask-slots:0", de, en));
    let (de, en) = ("Handelsregeln", "Trading rules");
    buttons.push(secondary(cx, "wm:e:ask-market:0", de, en));
    buttons.push(secondary(cx, "wm:e:account:0", "Zurück", "Back"));
    Ok(view.buttons(buttons))
}

pub fn state(cx: &Context, active: bool) -> &'static str {
    if active {
        cx.lang().text("✅ aktiv", "✅ active")
    } else {
        cx.lang().text("⏸️ ausgeschaltet", "⏸️ switched off")
    }
}

/// Button for switching something on or off.
pub fn switch(cx: &Context, id: &str, active: bool) -> Component {
    if active {
        let label = cx.t("Ausschalten", "Switch off");
        button(format!("{id}:off"), label, ButtonStyle::Danger)
    } else {
        let label = cx.t("Einschalten", "Switch on");
        button(format!("{id}:on"), label, ButtonStyle::Success)
    }
}

fn currency_details(cx: &Context, c: &Currency) -> View {
    let owner = match c.scope {
        Scope::Account => cx.t("gehört zum Konto", "belongs to the account"),
        Scope::Character => cx.t("gehört zum Charakter", "belongs to the character"),
    };
    let mut text = format!(
        "**{}** ({}) · {}\n{owner}",
        c.name,
        c.symbol,
        state(cx, c.active)
    );
    if c.dm_only {
        text.push_str(cx.t(", nur für DMs", ", for DMs only"));
    }
    if c.tradable {
        text.push_str(cx.t(", handelbar", ", tradable"));
    }
    let mut add = |de, en, reward: Reward| {
        if reward != Reward::default() {
            let (quest, hour) = (c.format(reward.per_quest), c.format(reward.per_hour));
            let per = cx.t("je Quest", "per quest");
            let each = cx.t("je Stunde", "per hour");
            text.push_str(&format!("\n{}: {quest} {per}, {hour} {each}", cx.t(de, en)));
        }
    };
    add("Spieler", "Players", c.player_reward);
    add("DM", "DM", c.dm_reward);
    let id = c.id;
    View::new(text).buttons(vec![
        button(
            format!("wm:e:edit-currency:{id}"),
            cx.t("Bearbeiten", "Edit"),
            ButtonStyle::Primary,
        ),
        secondary(
            cx,
            &format!("wm:e:ask-rewards:{id}"),
            "Belohnungen",
            "Rewards",
        ),
        switch(cx, &format!("wm:e:switch-currency:{id}"), c.active),
        secondary(cx, "wm:e:manage:0", "Zurück", "Back"),
    ])
}

fn currency_form(cx: &Context, old: Option<&Currency>) -> Form {
    let mut dm_only = option(cx.t("Nur für DMs", "For DMs only"), "", "dm");
    dm_only.default = old.is_some_and(|c| c.dm_only);
    let mut tradable = option(cx.t("Handelbar", "Tradable"), "", "trade");
    tradable.default = old.is_some_and(|c| c.tradable);
    let placeholder = cx.t("Nichts davon", "None of these");
    let mut uses = multi_menu("uses", placeholder, vec![dm_only, tradable], 2);
    uses.required = Some(false);
    let mut fields = vec![
        field(
            "Name",
            "",
            line("name", old.map_or("", |c| &c.name), true, 40),
        ),
        field(
            "Symbol",
            cx.t(
                "Kürzel oder Emoji, z. B. GP",
                "Short form or emoji, e.g. GP",
            ),
            line("symbol", old.map_or("", |c| &c.symbol), true, 40),
        ),
        field(cx.t("Besonderheiten", "Special features"), "", uses),
    ];
    // Both are fixed after creation, see `save_currency`.
    if old.is_none() {
        let scopes = vec![
            option(cx.t("Konto", "Account"), "", "account"),
            option(cx.t("Charakter", "Character"), "", "character"),
        ];
        fields.push(field(
            cx.t("Gehört zu", "Belongs to"),
            cx.t(
                "Später nicht änderbar. DM-Belohnungen brauchen „Konto“.",
                "Cannot be changed later. DM rewards need \"Account\".",
            ),
            menu("scope", "…", scopes),
        ));
        fields.push(field(
            cx.t("Nachkommastellen", "Decimals"),
            cx.t(
                "0 bis 4, später nicht änderbar",
                "0 to 4, cannot be changed later",
            ),
            line("decimals", "0", true, 1),
        ));
    }
    Form {
        id: format!("wm:e:save-currency:{}", old.map_or(0, |c| c.id)),
        title: cx.t("Währung", "Currency").into(),
        fields,
    }
}

fn read_currency_form(old: Option<Currency>, input: &Input) -> Result<Currency> {
    let mut currency = match old {
        Some(currency) => currency,
        None => Currency {
            id: 0,
            name: String::new(),
            symbol: String::new(),
            decimals: input.number("decimals")?,
            scope: match input.text("scope") {
                "character" => Scope::Character,
                _ => Scope::Account,
            },
            dm_only: false,
            tradable: false,
            player_reward: Reward::default(),
            dm_reward: Reward::default(),
            active: true,
        },
    };
    currency.name = input.text("name").into();
    currency.symbol = input.text("symbol").into();
    let on = |id: &str| input.choices("uses").iter().any(|v| v == id);
    (currency.dm_only, currency.tradable) = (on("dm"), on("trade"));
    Ok(currency)
}

fn reward_form(cx: &Context, c: &Currency) -> Form {
    let amount = |id, value| line(id, c.format_number(value), true, 12);
    Form {
        id: format!("wm:e:rewards:{}", c.id),
        title: cx.t("Belohnungen", "Rewards").into(),
        fields: vec![
            field(
                cx.t("Spieler: je Quest", "Players: per quest"),
                "",
                amount("player-quest", c.player_reward.per_quest),
            ),
            field(
                cx.t("Spieler: je Stunde", "Players: per hour"),
                "",
                amount("player-hour", c.player_reward.per_hour),
            ),
            field(
                cx.t("DM: je Quest", "DM: per quest"),
                "",
                amount("dm-quest", c.dm_reward.per_quest),
            ),
            field(
                cx.t("DM: je Stunde", "DM: per hour"),
                cx.t(
                    "Die Prozente nach Schwierigkeit gelten wie bei XP.",
                    "The percentages by difficulty apply as for XP.",
                ),
                amount("dm-hour", c.dm_reward.per_hour),
            ),
        ],
    }
}

fn rule_details(cx: &Context, exchange: &Exchange) -> View {
    let Exchange { rule, from, to } = exchange;
    let text = format!(
        "**{} → {}** · {}\n{}",
        from.name,
        to.name,
        state(cx, rule.active),
        rate(cx, exchange)
    );
    View::new(text).buttons(vec![
        button(
            format!("wm:e:edit-rule:{}", rule.id),
            cx.t("Bearbeiten", "Edit"),
            ButtonStyle::Primary,
        ),
        switch(cx, &format!("wm:e:switch-rule:{}", rule.id), rule.active),
        secondary(cx, "wm:e:manage:0", "Zurück", "Back"),
    ])
}

/// Menu inside a form for choosing one of the currencies.
pub fn currency_menu(id: &str, currencies: &[Currency], current: Option<u64>) -> Component {
    let options = currencies.iter().map(|c| {
        let mut option = option(&c.name, &c.symbol, c.id.to_string());
        option.default = current == Some(c.id);
        option
    });
    menu(id, "…", options.collect()).into()
}

fn new_rule_form(cx: &Context) -> Result<Reply> {
    let currencies = cx.guild.currencies()?;
    if currencies.is_empty() {
        let text = cx.t("Zuerst eine Währung anlegen.", "Create a currency first.");
        return Ok(Reply::Say(text.into()));
    }
    Ok(Reply::Ask(Form {
        id: "wm:e:create-rule:0".into(),
        title: cx.t("Neuer Umtausch", "New exchange").into(),
        fields: vec![
            field(
                cx.t("Von", "From"),
                "",
                currency_menu("from", &currencies, None),
            ),
            field(
                cx.t("Betrag, den man gibt", "Amount to give"),
                "",
                line("give", "", true, 12),
            ),
            field(
                cx.t("Nach", "To"),
                "",
                currency_menu("to", &currencies, None),
            ),
            field(
                cx.t("Betrag, den man bekommt", "Amount to get"),
                "",
                line("get", "", true, 12),
            ),
        ],
    }))
}

fn rule_form(cx: &Context, exchange: &Exchange) -> Form {
    let Exchange { rule, from, to } = exchange;
    Form {
        id: format!("wm:e:save-rule:{}", rule.id),
        title: cx.t("Umtausch", "Exchange").into(),
        fields: vec![
            field(
                cx.t("Betrag, den man gibt", "Amount to give"),
                "",
                line("give", from.format_number(rule.give), true, 12),
            ),
            field(
                cx.t("Betrag, den man bekommt", "Amount to get"),
                "",
                line("get", to.format_number(rule.get), true, 12),
            ),
            field(
                cx.t(
                    "Zusätzlich je Charakterlevel",
                    "Additionally per character level",
                ),
                "",
                line("level", to.format_number(rule.get_per_level), true, 12),
            ),
            field(
                cx.t("Gebühr je Umtausch", "Fee per exchange"),
                cx.t(
                    "In der Währung, die man gibt",
                    "In the currency that is given",
                ),
                line("fee", from.format_number(rule.fee), true, 12),
            ),
            field(
                cx.t("Mindestlevel", "Minimum level"),
                cx.t("Leer lassen für keines", "Leave empty for none"),
                line(
                    "min",
                    rule.min_level.map_or(String::new(), |l| l.to_string()),
                    false,
                    3,
                ),
            ),
        ],
    }
}

fn slot_form(cx: &Context) -> Form {
    let slots = cx.settings.character_slots;
    Form {
        id: "wm:e:slots:0".into(),
        title: cx.t("Charakterplätze", "Character slots").into(),
        fields: vec![field(
            cx.t("Charaktere je Person", "Characters per person"),
            cx.t(
                "1 bis 25; leer = 25. Weitere Plätze kann der Shop verkaufen.",
                "1 to 25; empty = 25. The shop can sell more places.",
            ),
            line(
                "slots",
                slots.map_or(String::new(), |s| s.to_string()),
                false,
                2,
            ),
        )],
    }
}

/// Rules for trading and the auction house.
fn market_form(cx: &Context) -> Form {
    let s = &cx.settings;
    let mut trade = option(cx.t("Beim Handel", "When trading"), "", "trade");
    trade.default = s.trade_own_account;
    let mut auction = option(
        cx.t("Im Auktionshaus", "In the auction house"),
        "",
        "auction",
    );
    auction.default = s.auction_own_account;
    let mut own = multi_menu("own", cx.t("Aus", "Off"), vec![trade, auction], 2);
    own.required = Some(false);
    let number = |id, value: u32| line(id, value.to_string(), true, 4);
    Form {
        id: "wm:e:market:0".into(),
        title: cx.t("Handelsregeln", "Trading rules").into(),
        fields: vec![
            field(
                cx.t("Geschäfte mit sich selbst", "Deals with oneself"),
                cx.t(
                    "Zwischen eigenen Charakteren; normalerweise aus",
                    "Between own characters; normally off",
                ),
                own,
            ),
            field(
                cx.t("Handel: Gebühr in Prozent", "Trading: fee in percent"),
                cx.t("Nur auf Währungen", "Only for currencies"),
                number("trade-fee", s.trade_fee_percent),
            ),
            field(
                cx.t("Auktion: Gebühr in Prozent", "Auction: fee in percent"),
                cx.t("Zahlt der Verkäufer", "Paid by the seller"),
                number("auction-fee", s.auction_fee_percent),
            ),
            field(
                cx.t(
                    "Auktion: Gebotsschritt in Prozent",
                    "Auction: bid step in percent",
                ),
                "",
                number("step", s.auction_step_percent),
            ),
            field(
                cx.t("Auktion: höchstens Stunden", "Auction: hours at most"),
                "",
                number("hours", s.auction_max_hours),
            ),
        ],
    }
}

fn correction_form(cx: &Context, character: u64) -> Form {
    Form {
        id: format!("wm:e:correct:{character}"),
        title: cx.t("Guthaben korrigieren", "Correct goods").into(),
        fields: vec![
            field(
                cx.t("Währung oder Gegenstand", "Currency or item"),
                cx.t(
                    "Der genaue Name, oder „Charakterplatz“",
                    "The exact name, or \"Character slot\"",
                ),
                line("good", "", true, 80),
            ),
            field(
                cx.t("Menge", "Amount"),
                cx.t(
                    "Zum Abziehen mit Minus, z. B. -5",
                    "Use a minus to subtract, e.g. -5",
                ),
                line("amount", "", true, 13),
            ),
            field(
                cx.t("Begründung", "Reason"),
                "",
                line("note", "", true, 200),
            ),
        ],
    }
}

/// Book by name. What belongs to the account goes to the account of the
/// character's player.
fn correct(cx: &Context, id: u64, input: &Input) -> Result<String> {
    let characters = cx.guild.all_characters(&cx.actor)?;
    let Some(character) = characters.iter().find(|c| c.id == id) else {
        return Ok(cx.t("Nicht gefunden.", "Not found.").into());
    };
    let amount = input.text("amount");
    let (positive, negative) = (amount.trim_start_matches('+'), amount.strip_prefix('-'));
    let number = negative.unwrap_or(positive);
    let name = input.text("good");
    let Stack { good, amount } = if name.to_lowercase() == slot_name(cx).to_lowercase() {
        Stack {
            good: Good::Slot,
            amount: parse_number(number)?,
        }
    } else {
        named_stack(cx, number, name)?
    };
    let scope = scope_of(cx, good)?;
    let owner = match scope {
        Scope::Account => Owner::Account(character.owner),
        Scope::Character => Owner::Character(id),
    };
    let amount = i64::try_from(amount).unwrap_or(i64::MAX);
    let amount = if negative.is_some() { -amount } else { amount };
    cx.guild
        .correct_goods(&cx.actor, owner, good, amount, input.text("note"))?;
    Ok(cx.t("Gebucht.", "Booked.").into())
}

/// Rewards of a completed quest: `20 GP`, `DM 3 ⭐`.
pub fn paid_text(cx: &Context, paid: &[westmarch_core::economy::Paid]) -> Result<String> {
    let mut text = String::new();
    if paid.is_empty() || !cx.settings.has(Feature::Economy) {
        return Ok(text);
    }
    for currency in cx.guild.currencies()? {
        let Some(paid) = paid.iter().find(|p| p.currency == currency.id) else {
            continue;
        };
        if paid.player > 0 {
            text.push_str(&format!(" · {}", currency.format(paid.player)));
        }
        if paid.dm > 0 {
            text.push_str(&format!(" · DM {}", currency.format(paid.dm)));
        }
    }
    Ok(text)
}
