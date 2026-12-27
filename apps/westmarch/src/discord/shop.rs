//! Pages for the shop, the inventory of a character, and the catalogue.
use super::{
    characters::{chosen, home_button, unknown},
    economy::{
        confirm_buttons, currency_menu, optional_number, order_form, slot_name, state, switch,
        Order,
    },
    ui::{
        button, field, line, menu, option, paragraph, parse_number, server_menu, shorten, Context,
        Form, Input, Reply, View,
    },
};
use anyhow::Result;
use twilight_model::{
    channel::message::component::{ButtonStyle, Component, SelectDefaultValue, SelectMenuType},
    id::Id,
};
use westmarch_core::{
    economy::{Good, Scope},
    settings::Feature,
    shop::{Item, ItemText, Listing, Offer},
};

/// Buttons and forms, `wm:b:<action>:<offer, item, character or page>:<rest>`.
pub fn handle(cx: &Context, action: &str, id: u64, rest: &str, input: &Input) -> Result<Reply> {
    let (guild, actor) = (cx.guild, &cx.actor);
    let item_page = |item: Item| Ok(Reply::Show(item_details(cx, &item)));
    let offer_page = |listing: Listing| Ok(Reply::Show(offer_details(cx, &listing)));
    // The core checks the permission for every change; this keeps useless
    // pages away from everyone else.
    let managing = matches!(
        action,
        "items"
            | "item"
            | "show-item"
            | "new-item"
            | "edit-item"
            | "ask-import"
            | "offers"
            | "offer"
            | "show-offer"
            | "ask-offer"
            | "edit-offer"
    );
    if managing && !cx.is_moderator() {
        let text = cx.t(
            "Das dürfen nur Moderatoren.",
            "Only moderators can do this.",
        );
        return Ok(Reply::Say(text.into()));
    }
    match action {
        "list" => list(cx, usize::try_from(id)?).map(Reply::Show),
        "pick" => Ok(Reply::Show(details(
            cx,
            &guild.offer(actor, chosen(input)?)?,
        ))),
        "ask-buy" => {
            let listing = guild.offer(actor, id)?;
            let label = cx.t("Anzahl", "Number");
            let hint = name(cx, &listing);
            let form = format!("wm:b:quote:{id}");
            order_form(cx, form, listing.needs_character(), label, &hint)
        }
        "quote" => preview(cx, id, Order::from_form(input)?).map(Reply::Show),
        "buy" => {
            let (order, quote) = Order::from_button(rest)?;
            guild.buy(actor, id, order.character, order.count, quote)?;
            let mut view = list(cx, 0)?;
            let done = cx.t("✅ Gekauft!", "✅ Purchased!");
            view.text = format!("{done}\n\n{}", view.text);
            Ok(Reply::Show(view))
        }
        "inventory" => inventory(cx, id, rest.parse().unwrap_or(0)).map(Reply::Show),
        "ask-use" => {
            let character = guild.own_character(actor, id)?;
            let item = guild.item(chosen(input)?)?;
            let count = character.goods.count(Good::Item(item.id));
            Ok(Reply::Ask(use_form(cx, id, &item, count)))
        }
        "use" => {
            guild.use_item(actor, id, parse_number(rest)?, input.number("count")?)?;
            inventory(cx, id, 0).map(Reply::Show)
        }

        "items" => items(cx, usize::try_from(id)?).map(Reply::Show),
        "item" => item_page(guild.item(chosen(input)?)?),
        "show-item" => item_page(guild.item(id)?),
        "new-item" => {
            let form = format!("wm:b:save-item:0:{rest}");
            Ok(Reply::Ask(item_form(cx, form, &ItemText::default())))
        }
        "edit-item" => {
            let form = format!("wm:b:save-item:{id}");
            Ok(Reply::Ask(item_form(cx, form, &guild.item(id)?.text)))
        }
        "save-item" => {
            let text = ItemText {
                name: input.text("name").into(),
                category: input.text("category").into(),
                rarity: input.text("rarity").into(),
                source: input.text("source").into(),
                description: input.text("description").into(),
            };
            let scope = match (id, rest) {
                (0, "account") => Scope::Account,
                (0, _) => Scope::Character,
                _ => guild.item(id)?.scope,
            };
            let tradable = id > 0 && guild.item(id)?.tradable;
            let item = Item {
                id,
                text,
                scope,
                tradable,
            };
            item_page(guild.save_item(actor, item)?)
        }
        "switch-trade" => {
            let mut item = guild.item(id)?;
            item.tradable = rest == "on";
            item_page(guild.save_item(actor, item)?)
        }
        "ask-import" => Ok(Reply::Ask(import_form(cx))),
        "import" => import(cx, input.text("lines")).map(Reply::Show),

        "offers" => offers(cx, usize::try_from(id)?).map(Reply::Show),
        "offer" => offer_page(guild.offer(actor, chosen(input)?)?),
        "show-offer" => offer_page(guild.offer(actor, id)?),
        // `id` is the item; 0 stands for a character slot.
        "ask-offer" => offer_form(cx, format!("wm:b:create-offer:{id}"), None),
        "create-offer" => {
            let good = if id == 0 { Good::Slot } else { Good::Item(id) };
            offer_page(guild.create_offer(actor, OfferForm::read(cx, input)?.create(good))?)
        }
        "edit-offer" => {
            let listing = guild.offer(actor, id)?;
            // The form remembers which stock it showed, see `Offer::set_stock`.
            let stock = listing.offer.stock.map_or(String::new(), |s| s.to_string());
            offer_form(cx, format!("wm:b:save-offer:{id}:{stock}"), Some(&listing))
        }
        "save-offer" => {
            let form = OfferForm::read(cx, input)?;
            let seen_stock = match rest {
                "" => None,
                stock => Some(parse_number(stock)?),
            };
            let change = |offer: &mut Offer| form.apply(offer, seen_stock);
            offer_page(guild.change_offer(actor, id, change)?)
        }
        "offer-role" => {
            let role = input.values.first().map(|v| parse_number(v)).transpose()?;
            let change = |offer: &mut Offer| {
                offer.role = role;
                Ok(())
            };
            offer_page(guild.change_offer(actor, id, change)?)
        }
        "switch-offer" => {
            let change = |offer: &mut Offer| {
                offer.active = rest == "on";
                Ok(())
            };
            offer_page(guild.change_offer(actor, id, change)?)
        }
        _ => Ok(Reply::Say(unknown(cx))),
    }
}

fn secondary(cx: &Context, id: &str, de: &str, en: &str) -> Component {
    button(id, cx.t(de, en), ButtonStyle::Secondary)
}

fn name(cx: &Context, listing: &Listing) -> String {
    match &listing.item {
        Some(item) => item.text.name.clone(),
        None => slot_name(cx).into(),
    }
}

/// Price and conditions in one line.
fn conditions(cx: &Context, listing: &Listing) -> String {
    let offer = &listing.offer;
    let mut text = listing.currency.format(offer.price);
    let mut add = |de, en, value: Option<String>| {
        if let Some(value) = value {
            text.push_str(&format!(" · {} {value}", cx.t(de, en)));
        }
    };
    add("noch", "left:", offer.stock.map(|v| v.to_string()));
    add(
        "je Person höchstens",
        "per person at most",
        offer.per_person.map(|v| v.to_string()),
    );
    add(
        "ab Level",
        "from level",
        offer.min_level.map(|v| v.to_string()),
    );
    text
}

fn offer_menu(cx: &Context, id: &str, listings: &[Listing]) -> Option<Component> {
    let options: Vec<_> = listings
        .iter()
        .map(|l| {
            let mut about = conditions(cx, l);
            if !l.offer.active {
                about = format!("{} · {about}", state(cx, false));
            }
            option(&name(cx, l), &about, l.offer.id.to_string())
        })
        .collect();
    let placeholder = cx.t("Angebot öffnen …", "Open an offer …");
    (!options.is_empty()).then(|| menu(id, placeholder, options).into())
}

fn list(cx: &Context, page: usize) -> Result<View> {
    let mut offers = cx.guild.offers(&cx.actor, false)?;
    offers.sort_by_cached_key(|l| name(cx, l).to_lowercase());
    let mut view = View::new("**Shop**");
    let (shown, mut buttons) = cx.page(&offers, page, |p| format!("wm:b:list:{p}"));
    for listing in shown {
        let (name, about) = (name(cx, listing), conditions(cx, listing));
        view.text.push_str(&format!("\n• {name} · {about}"));
    }
    match offer_menu(cx, "wm:b:pick:0", shown) {
        Some(menu) => view = view.row(menu),
        None => view.text.push_str(cx.t(
            "\nZurzeit gibt es keine Angebote.",
            "\nThere are no offers at the moment.",
        )),
    }
    if cx.is_moderator() {
        buttons.push(secondary(cx, "wm:b:items:0", "Katalog", "Catalogue"));
        let (de, en) = ("Angebote verwalten", "Manage offers");
        buttons.push(secondary(cx, "wm:b:offers:0", de, en));
    }
    buttons.push(home_button(cx));
    Ok(view.buttons(buttons))
}

fn item_text(cx: &Context, item: &Item) -> String {
    let text = &item.text;
    let mut lines = format!("**{}**", text.name);
    let details = [&text.category, &text.rarity, &text.source];
    let details: Vec<&str> = details
        .into_iter()
        .map(String::as_str)
        .filter(|t| !t.is_empty())
        .collect();
    if !details.is_empty() {
        lines.push_str(&format!("\n*{}*", details.join(" · ")));
    }
    if item.scope == Scope::Account {
        lines.push_str(cx.t(
            "\nFreischaltung für dein ganzes Konto",
            "\nUnlock for your whole account",
        ));
    }
    if item.tradable {
        lines.push_str(cx.t("\nHandelbar", "\nTradable"));
    }
    if !text.description.is_empty() {
        lines.push_str(&format!("\n\n{}", text.description));
    }
    lines
}

fn listing_text(cx: &Context, listing: &Listing) -> String {
    let about = match &listing.item {
        Some(item) => item_text(cx, item),
        None => format!("**{}**", slot_name(cx)),
    };
    format!("{about}\n\n{}", conditions(cx, listing))
}

fn details(cx: &Context, listing: &Listing) -> View {
    View::new(listing_text(cx, listing)).buttons(vec![
        button(
            format!("wm:b:ask-buy:{}", listing.offer.id),
            cx.t("Kaufen", "Buy"),
            ButtonStyle::Success,
        ),
        secondary(cx, "wm:b:list:0", "Zurück", "Back"),
    ])
}

fn preview(cx: &Context, id: u64, order: Order) -> Result<View> {
    let listing = cx.guild.offer(&cx.actor, id)?;
    let (character, count) = (order.character, order.count);
    let quote = cx.guild.quote_purchase(&cx.actor, id, character, count)?;
    let on_character = listing.item.as_ref().map(|i| i.scope) == Some(Scope::Character);
    let receiver = match character.filter(|_| on_character) {
        Some(id) => cx.guild.own_character(&cx.actor, id)?.name,
        None => cx.t("dein Konto", "your account").into(),
    };
    let currency = &listing.currency;
    let text = cx
        .t(
            "**Kauf bestätigen**\n{count} × {name} für {receiver}\nPreis: {pay}\nDein Guthaben: {balance}",
            "**Confirm purchase**\n{count} × {name} for {receiver}\nPrice: {pay}\nYour balance: {balance}",
        )
        .replace("{count}", &count.to_string())
        .replace("{pay}", &currency.format(quote.pay))
        .replace("{balance}", &currency.format(quote.balance))
        .replace("{name}", &name(cx, &listing))
        .replace("{receiver}", &receiver);
    let confirm = format!("wm:b:buy:{id}:{}", order.for_button(quote));
    Ok(View::new(text).buttons(confirm_buttons(cx, quote, confirm, "wm:b:list:0")))
}

/// Items of an own character.
fn inventory(cx: &Context, id: u64, page: usize) -> Result<View> {
    let character = cx.guild.own_character(&cx.actor, id)?;
    let title = cx.t("Inventar", "Inventory");
    let mut view = View::new(format!("**{}** · {title}", character.name));
    let owned: Vec<_> = character.goods.items.iter().collect();
    let (shown, mut buttons) = cx.page(&owned, page, |p| format!("wm:b:inventory:{id}:{p}"));
    let mut options = Vec::new();
    for (item, count) in shown {
        let item = cx.guild.item(**item)?;
        let line = format!("{count} × {}", item.text.name);
        view.text.push_str(&format!("\n• {line}"));
        options.push(option(&line, &item.text.category, item.id.to_string()));
    }
    if options.is_empty() {
        view.text.push_str(cx.t("\nLeer.", "\nEmpty."));
    } else {
        let placeholder = cx.t("Verbrauchen …", "Use up …");
        view = view.row(menu(&format!("wm:b:ask-use:{id}"), placeholder, options));
    }
    let back = format!("wm:c:show:{id}");
    buttons.push(secondary(cx, &back, "Zurück", "Back"));
    Ok(view.buttons(buttons))
}

fn use_form(cx: &Context, character: u64, item: &Item, count: u64) -> Form {
    let hint = format!(
        "{} · {count} {}",
        item.text.name,
        cx.t("vorhanden", "owned")
    );
    Form {
        id: format!("wm:b:use:{character}:{}", item.id),
        title: cx.t("Gegenstand verbrauchen", "Use up an item").into(),
        fields: vec![field(
            cx.t("Anzahl", "Number"),
            &shorten(&hint),
            line("count", "1", true, 10),
        )],
    }
}

/// The catalogue, for moderators.
fn items(cx: &Context, page: usize) -> Result<View> {
    let items = cx.guild.items()?;
    let title = cx.t("**Katalog**", "**Catalogue**");
    let mut view = View::new(format!("{title}: {}", items.len()));
    let (shown, buttons) = cx.page(&items, page, |p| format!("wm:b:items:{p}"));
    let options: Vec<_> = shown
        .iter()
        .map(|i| option(&i.text.name, &i.text.category, i.id.to_string()))
        .collect();
    if !options.is_empty() {
        let placeholder = cx.t("Gegenstand öffnen …", "Open an item …");
        view = view.row(menu("wm:b:item:0", placeholder, options));
    }
    let new = cx.t("Neuer Gegenstand", "New item");
    Ok(view.buttons(buttons).buttons(vec![
        button("wm:b:new-item:0:character", new, ButtonStyle::Primary),
        secondary(
            cx,
            "wm:b:new-item:0:account",
            "Neue Freischaltung",
            "New unlock",
        ),
        secondary(cx, "wm:b:ask-import:0", "Liste einfügen", "Paste a list"),
        secondary(cx, "wm:b:list:0", "Zurück", "Back"),
    ]))
}

fn item_details(cx: &Context, item: &Item) -> View {
    let id = item.id;
    let mut buttons = vec![
        button(
            format!("wm:b:ask-offer:{id}"),
            cx.t("Im Shop anbieten", "Offer in the shop"),
            ButtonStyle::Success,
        ),
        secondary(cx, &format!("wm:b:edit-item:{id}"), "Bearbeiten", "Edit"),
    ];
    let (switch, de, en) = if item.tradable {
        ("off", "Handel sperren", "Forbid trading")
    } else {
        ("on", "Handel erlauben", "Allow trading")
    };
    let trade = format!("wm:b:switch-trade:{id}:{switch}");
    buttons.push(secondary(cx, &trade, de, en));
    if cx.settings.features.contains(&Feature::Crafting) {
        let recipe = format!("wm:f:new:{id}");
        buttons.push(secondary(cx, &recipe, "Rezept anlegen", "Create a recipe"));
    }
    buttons.push(secondary(cx, "wm:b:items:0", "Zurück", "Back"));
    View::new(item_text(cx, item)).buttons(buttons)
}

fn item_form(cx: &Context, id: String, text: &ItemText) -> Form {
    Form {
        id,
        title: cx.t("Gegenstand", "Item").into(),
        fields: vec![
            field("Name", "", line("name", &text.name, true, 80)),
            field(
                cx.t("Kategorie", "Category"),
                "",
                line("category", &text.category, false, 50),
            ),
            field(
                cx.t("Seltenheit", "Rarity"),
                "",
                line("rarity", &text.rarity, false, 50),
            ),
            field(
                cx.t("Quelle", "Source"),
                cx.t(
                    "Buch oder Autor; bei SRD-Inhalten auch die Lizenz",
                    "Book or author; for SRD contents also the license",
                ),
                line("source", &text.source, false, 100),
            ),
            field(
                cx.t("Beschreibung", "Description"),
                "",
                paragraph("description", &text.description, false, 1000),
            ),
        ],
    }
}

fn import_form(cx: &Context) -> Form {
    Form {
        id: "wm:b:import:0".into(),
        title: cx.t("Liste einfügen", "Paste a list").into(),
        fields: vec![field(
            cx.t("Ein Gegenstand je Zeile", "One item per line"),
            cx.t(
                "Name | Kategorie | Seltenheit | Quelle | Beschreibung (nur der Name ist Pflicht)",
                "Name | category | rarity | source | description (only the name is required)",
            ),
            paragraph("lines", "", true, 4000),
        )],
    }
}

fn import(cx: &Context, lines: &str) -> Result<View> {
    let result = cx.guild.import_items(&cx.actor, lines, Scope::Character)?;
    let mut view = items(cx, 0)?;
    let mut text = format!("{} {}", result.added, cx.t("hinzugefügt.", "added."));
    if !result.skipped.is_empty() {
        let skipped = cx.t("Bereits vorhanden, unverändert", "Already there, unchanged");
        text.push_str(&format!("\n{skipped}: {}", result.skipped.join(", ")));
    }
    view.text = format!("{}\n\n{text}", view.text);
    Ok(view)
}

/// All offers, for moderators.
fn offers(cx: &Context, page: usize) -> Result<View> {
    let offers = cx.guild.offers(&cx.actor, true)?;
    let mut view = View::new(cx.t(
        "**Angebote verwalten**\nNeue Angebote entstehen im Katalog.",
        "**Manage offers**\nNew offers are created in the catalogue.",
    ));
    let (shown, mut buttons) = cx.page(&offers, page, |p| format!("wm:b:offers:{p}"));
    if let Some(menu) = offer_menu(cx, "wm:b:offer:0", shown) {
        view = view.row(menu);
    }
    let (de, en) = ("Charakterplatz anbieten", "Offer a character slot");
    buttons.push(secondary(cx, "wm:b:ask-offer:0", de, en));
    buttons.push(secondary(cx, "wm:b:items:0", "Katalog", "Catalogue"));
    buttons.push(secondary(cx, "wm:b:list:0", "Zurück", "Back"));
    Ok(view.buttons(buttons))
}

fn offer_details(cx: &Context, listing: &Listing) -> View {
    let offer = &listing.offer;
    let text = format!("{}\n{}", state(cx, offer.active), listing_text(cx, listing));
    let role = offer.role.and_then(Id::new_checked);
    let id = offer.id;
    View::new(text)
        .row(server_menu(
            &format!("wm:b:offer-role:{id}"),
            cx.t(
                "Nur für eine Rolle (leer = alle)",
                "Only for a role (empty = all)",
            ),
            SelectMenuType::Role,
            role.map(SelectDefaultValue::Role),
        ))
        .buttons(vec![
            button(
                format!("wm:b:edit-offer:{id}"),
                cx.t("Bearbeiten", "Edit"),
                ButtonStyle::Primary,
            ),
            switch(cx, &format!("wm:b:switch-offer:{id}"), offer.active),
            secondary(cx, "wm:b:offers:0", "Zurück", "Back"),
        ])
}

fn offer_form(cx: &Context, id: String, old: Option<&Listing>) -> Result<Reply> {
    let mut currencies = cx.guild.currencies()?;
    let current = old.map(|l| l.offer.currency);
    currencies.retain(|c| c.active || Some(c.id) == current);
    if currencies.is_empty() {
        let text = cx.t(
            "Zuerst muss ein Administrator eine Währung anlegen.",
            "An administrator has to create a currency first.",
        );
        return Ok(Reply::Say(text.into()));
    }
    let price = old.map_or(String::new(), |l| l.currency.format_number(l.offer.price));
    let number = |id, value: Option<u64>| {
        let value = value.map_or(String::new(), |v| v.to_string());
        line(id, value, false, 9)
    };
    let offer = old.map(|l| &l.offer);
    let empty = cx.t("Leer lassen für unbegrenzt", "Leave empty for unlimited");
    Ok(Reply::Ask(Form {
        id,
        title: cx.t("Angebot", "Offer").into(),
        fields: vec![
            field(
                cx.t("Währung", "Currency"),
                "",
                currency_menu("currency", &currencies, current),
            ),
            field(
                cx.t("Preis je Stück", "Price per piece"),
                "",
                line("price", price, true, 12),
            ),
            field(
                cx.t("Vorrat", "Stock"),
                empty,
                number("stock", offer.and_then(|o| o.stock)),
            ),
            field(
                cx.t("Höchstens je Person", "At most per person"),
                empty,
                number("person", offer.and_then(|o| o.per_person)),
            ),
            field(
                cx.t("Mindestlevel", "Minimum level"),
                cx.t("Leer lassen für keines", "Leave empty for none"),
                number("level", offer.and_then(|o| o.min_level).map(u64::from)),
            ),
        ],
    }))
}

/// What a moderator has entered.
struct OfferForm {
    currency: u64,
    price: u64,
    stock: Option<u64>,
    per_person: Option<u64>,
    min_level: Option<u8>,
}

impl OfferForm {
    fn read(cx: &Context, input: &Input) -> Result<Self> {
        let currency = cx.guild.currency(input.number("currency")?)?;
        Ok(Self {
            currency: currency.id,
            price: currency.parse(input.text("price"))?,
            stock: optional_number(input, "stock")?,
            per_person: optional_number(input, "person")?,
            min_level: optional_number(input, "level")?,
        })
    }

    fn create(self, good: Good) -> Offer {
        Offer {
            id: 0,
            good,
            currency: self.currency,
            price: self.price,
            stock: self.stock,
            per_person: self.per_person,
            min_level: self.min_level,
            role: None,
            active: true,
        }
    }

    fn apply(self, offer: &mut Offer, seen_stock: Option<u64>) -> Result<()> {
        offer.set_stock(seen_stock, self.stock)?;
        offer.currency = self.currency;
        offer.price = self.price;
        offer.per_person = self.per_person;
        offer.min_level = self.min_level;
        Ok(())
    }
}
