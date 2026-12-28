//! Item catalogue, shop offers and purchases.
use crate::{
    characters::Character,
    economy::{
        find_currency, goods, move_goods, own_approved, owner, require_may_spend,
        require_min_level, require_unused_name, Cause, Currency, Good, MoveReason, Owner, Quote,
        Scope, MAX_AMOUNT,
    },
    guild::{
        account, refusal, require, require_feature, require_right, text, Account, Actor, Guild,
    },
    settings::{load, Feature, Right, Settings, MAX_CHARACTERS},
    store::{Read, Record},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_ITEMS: usize = 2000;

/// Everything a moderator enters about an item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemText {
    pub name: String,
    pub category: String,
    pub rarity: String,
    /// Book or author, and the license if needed.
    pub source: String,
    pub description: String,
}

impl ItemText {
    fn checked(&self) -> Result<Self> {
        let optional = |value: &str, max, de, en| match value.trim() {
            "" => Ok(String::new()),
            value => text(value, max, de, en),
        };
        Ok(Self {
            name: text(&self.name, 80, "Name", "Name")?,
            category: optional(&self.category, 50, "Kategorie", "Category")?,
            rarity: optional(&self.rarity, 50, "Seltenheit", "Rarity")?,
            source: optional(&self.source, 100, "Quelle", "Source")?,
            description: optional(&self.description, 1000, "Beschreibung", "Description")?,
        })
    }

    /// One line of an import: name, category, rarity, source and description,
    /// separated by `|`. Everything after the name is optional.
    fn from_line(line: &str) -> Self {
        let mut parts = line.splitn(5, '|').map(|part| part.trim().to_owned());
        let mut next = || parts.next().unwrap_or_default();
        Self {
            name: next(),
            category: next(),
            rarity: next(),
            source: next(),
            description: next(),
        }
    }
}

/// An entry of the catalogue. Whether and for how much it is sold is decided
/// by offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    pub text: ItemText,
    /// Items of the account serve as unlocks for all characters.
    pub scope: Scope,
    /// Whether people may give it to each other.
    #[serde(default)]
    pub tradable: bool,
}

impl Record for Item {
    const KIND: &'static str = "item";
    fn id(&self) -> u64 {
        self.id
    }
}

impl Item {
    pub(crate) fn find(tx: &impl Read, id: u64) -> Result<Self> {
        tx.find(id)?.ok_or_else(|| {
            refusal(
                "Diesen Gegenstand gibt es nicht.",
                "This item does not exist.",
            )
        })
    }
}

/// How many items an import added, and which it left alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Imported {
    pub added: usize,
    pub skipped: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub id: u64,
    pub good: Good,
    pub currency: u64,
    /// For one piece.
    pub price: u64,
    /// `None` means unlimited.
    #[serde(default)]
    pub stock: Option<u64>,
    /// How many one person can buy in total.
    #[serde(default)]
    pub per_person: Option<u64>,
    #[serde(default)]
    pub min_level: Option<u8>,
    /// Only people with this role see and buy it.
    #[serde(default)]
    pub role: Option<u64>,
    pub active: bool,
}

impl Record for Offer {
    const KIND: &'static str = "offer";
    fn id(&self) -> u64 {
        self.id
    }
}

impl Offer {
    /// Change the stock in a form that showed `seen`.
    ///
    /// NOTE: People can buy while the form is open. An untouched field must not
    /// bring back what was sold, so the current stock stays.
    pub fn set_stock(&mut self, seen: Option<u64>, wanted: Option<u64>) -> Result<()> {
        if wanted == seen {
            return Ok(());
        }
        require(
            self.stock == seen,
            "Der Vorrat hat sich inzwischen geändert. Bitte das Angebot noch einmal bearbeiten.",
            "The stock has changed meanwhile. Please edit the offer again.",
        )?;
        self.stock = wanted;
        Ok(())
    }

    fn check(&self) -> Result<()> {
        require(
            !matches!(self.good, Good::Currency(_)),
            "Währungen werden über den Umtausch angeboten.",
            "Currencies are offered through the exchange.",
        )?;
        // NOTE: A price of 0 would make `Quote` useless against repeated
        // clicks, because the balance stays the same.
        require(
            (1..=MAX_AMOUNT).contains(&self.price),
            "Der Preis muss größer als 0 sein.",
            "The price must be greater than 0.",
        )
    }
}

/// An offer with everything needed to show it.
#[derive(Clone, Debug)]
pub struct Listing {
    pub offer: Offer,
    /// `None` for a character slot.
    pub item: Option<Item>,
    pub currency: Currency,
}

impl Listing {
    fn load(tx: &impl Read, offer: Offer) -> Result<Self> {
        let item = match offer.good {
            Good::Item(id) => Some(Item::find(tx, id)?),
            _ => None,
        };
        Ok(Self {
            item,
            currency: find_currency(tx, offer.currency)?,
            offer,
        })
    }

    fn scope(&self) -> Scope {
        self.item.as_ref().map_or(Scope::Account, |item| item.scope)
    }

    /// Whether the person has to choose one of their characters.
    pub fn needs_character(&self) -> bool {
        self.offer.min_level.is_some()
            || self.scope() == Scope::Character
            || self.currency.scope == Scope::Character
    }

    fn is_visible(&self, actor: &Actor, settings: &Settings) -> bool {
        self.offer.active
            && self.currency.active
            && self.offer.role.is_none_or(|r| actor.roles.contains(&r))
            && (!self.currency.dm_only || actor.is_dm(settings))
    }

    fn quote(
        &self,
        tx: &impl Read,
        actor: &Actor,
        settings: &Settings,
        character: Option<&Character>,
        count: u64,
    ) -> Result<Quote> {
        require(
            self.is_visible(actor, settings),
            "Dieses Angebot gibt es nicht mehr.",
            "This offer no longer exists.",
        )?;
        require_may_spend(actor, settings, &self.currency)?;
        require(
            (1..=1000).contains(&count),
            "Bitte eine Anzahl von 1 bis 1000 wählen.",
            "Please choose a number from 1 to 1000.",
        )?;
        require(
            self.offer.stock.is_none_or(|stock| count <= stock),
            "So viele sind nicht mehr vorrätig.",
            "Not that many are in stock.",
        )?;
        let account = account(tx, actor.user)?;
        let bought = account.purchases.get(&self.offer.id).copied().unwrap_or(0);
        if let Some(limit) = self.offer.per_person.filter(|max| bought + count > *max) {
            return Err(refusal(
                format!("Davon kann jede Person nur {limit} kaufen, du hast bereits {bought}."),
                format!("Each person can buy only {limit} of these, you already bought {bought}."),
            ));
        }
        if self.offer.good == Good::Slot {
            check_slots(settings, &account, count)?;
        }
        require_min_level(self.offer.min_level, character)?;
        let payer = owner(self.currency.scope, actor.user, character)?;
        Ok(Quote {
            pay: self.offer.price * count,
            receive: count,
            balance: goods(tx, payer)?.count(Good::Currency(self.currency.id)),
        })
    }
}

/// Nobody should pay for slots that cannot be used.
fn check_slots(settings: &Settings, account: &Account, count: u64) -> Result<()> {
    let base = settings.character_slots.unwrap_or(MAX_CHARACTERS);
    let slots = u64::from(base) + account.goods.slots + count;
    if slots > u64::from(MAX_CHARACTERS) {
        return Err(refusal(
            format!("Mehr als {MAX_CHARACTERS} Charaktere sind nicht möglich."),
            format!("More than {MAX_CHARACTERS} characters are not possible."),
        ));
    }
    Ok(())
}

fn find_offer(tx: &impl Read, id: u64) -> Result<Listing> {
    let offer = tx.find(id)?.ok_or_else(|| {
        refusal(
            "Dieses Angebot gibt es nicht mehr.",
            "This offer no longer exists.",
        )
    })?;
    Listing::load(tx, offer)
}

/// Common frame of all changes to the catalogue and the offers.
fn manage<T>(
    guild: &Guild,
    actor: &Actor,
    change: impl FnOnce(&mut crate::store::WriteTx) -> Result<T>,
) -> Result<T> {
    guild.db.write(|tx| {
        let settings = load(tx)?;
        require_feature(&settings, Feature::Shop)?;
        require_right(actor, &settings, Right::ManageShop)?;
        change(tx)
    })
}

fn require_space(items: usize) -> Result<()> {
    require(
        items <= MAX_ITEMS,
        "Der Katalog ist voll (höchstens 2000 Gegenstände).",
        "The catalogue is full (at most 2000 items).",
    )
}

impl Guild {
    /// The whole catalogue, sorted by category and name.
    pub fn items(&self) -> Result<Vec<Item>> {
        let mut items: Vec<Item> = self.db.read(Read::all)?;
        items.sort_by_cached_key(|i| (i.text.category.to_lowercase(), i.text.name.to_lowercase()));
        Ok(items)
    }

    pub fn item(&self, id: u64) -> Result<Item> {
        self.db.read(|tx| Item::find(tx, id))
    }

    /// Create an item (ID 0) or change an existing one.
    pub fn save_item(&self, actor: &Actor, mut item: Item) -> Result<Item> {
        manage(self, actor, |tx| {
            item.text = item.text.checked()?;
            if item.id == 0 {
                require_space(tx.all::<Item>()?.len() + 1)?;
                item.id = tx.next_id::<Item>()?;
                require_unused_name(tx, &item.text.name, Good::Item(item.id))?;
            } else {
                let old = Item::find(tx, item.id)?;
                // Copies already sold would have the wrong owner.
                require(
                    old.scope == item.scope,
                    "Die Zugehörigkeit lässt sich nicht mehr ändern.",
                    "The ownership can no longer be changed.",
                )?;
                if old.text.name != item.text.name {
                    require_unused_name(tx, &item.text.name, Good::Item(item.id))?;
                }
            }
            tx.save(&item)?;
            Ok(item)
        })
    }

    /// Add many items at once, one per line.
    ///
    /// NOTE: Existing names are skipped, never overwritten. The same list can
    /// be imported again without creating duplicates or losing changes.
    pub fn import_items(&self, actor: &Actor, lines: &str, scope: Scope) -> Result<Imported> {
        let lines = lines.lines().filter(|line| !line.trim().is_empty());
        self.add_items(actor, lines.map(ItemText::from_line), scope)
    }

    pub(crate) fn add_items(
        &self,
        actor: &Actor,
        texts: impl Iterator<Item = ItemText>,
        scope: Scope,
    ) -> Result<Imported> {
        manage(self, actor, |tx| {
            let existing = tx.all::<Item>()?.into_iter();
            let mut names: BTreeSet<String> =
                existing.map(|i| i.text.name.to_lowercase()).collect();
            let items = names.len();
            names.extend(tx.all::<Currency>()?.iter().map(|c| c.name.to_lowercase()));
            let (mut added, mut skipped) = (0, Vec::new());
            for text in texts {
                let text = text.checked()?;
                if !names.insert(text.name.to_lowercase()) {
                    skipped.push(text.name);
                    continue;
                }
                let id = tx.next_id::<Item>()?;
                tx.save(&Item {
                    id,
                    text,
                    scope,
                    tradable: false,
                })?;
                added += 1;
            }
            require_space(items + added)?;
            Ok(Imported { added, skipped })
        })
    }

    /// Offers the person can see, or all of them for moderators.
    pub fn offers(&self, actor: &Actor, all: bool) -> Result<Vec<Listing>> {
        self.db.read(|tx| {
            let settings = load(tx)?;
            let offers = tx.all::<Offer>()?.into_iter();
            let listings: Result<Vec<_>> = offers.map(|offer| Listing::load(tx, offer)).collect();
            let mut listings = listings?;
            let all = all && actor.may(&settings, Right::ManageShop);
            listings.retain(|l| all || l.is_visible(actor, &settings));
            Ok(listings)
        })
    }

    pub fn offer(&self, actor: &Actor, id: u64) -> Result<Listing> {
        self.db.read(|tx| {
            let (settings, listing) = (load(tx)?, find_offer(tx, id)?);
            require(
                actor.may(&settings, Right::ManageShop) || listing.is_visible(actor, &settings),
                "Dieses Angebot gibt es nicht mehr.",
                "This offer no longer exists.",
            )?;
            Ok(listing)
        })
    }

    /// Add an offer. Its ID is chosen here.
    pub fn create_offer(&self, actor: &Actor, mut offer: Offer) -> Result<Listing> {
        manage(self, actor, |tx| {
            offer.check()?;
            offer.id = tx.next_id::<Offer>()?;
            tx.save(&offer)?;
            Listing::load(tx, offer)
        })
    }

    /// Change an existing offer. `change` receives its current state, so that
    /// purchases made meanwhile are kept.
    pub fn change_offer(
        &self,
        actor: &Actor,
        id: u64,
        change: impl FnOnce(&mut Offer) -> Result<()>,
    ) -> Result<Listing> {
        manage(self, actor, |tx| {
            let mut offer = find_offer(tx, id)?.offer;
            change(&mut offer)?;
            offer.check()?;
            tx.save(&offer)?;
            Listing::load(tx, offer)
        })
    }

    /// Price and result, without changing anything.
    pub fn quote_purchase(
        &self,
        actor: &Actor,
        offer: u64,
        character: Option<u64>,
        count: u64,
    ) -> Result<Quote> {
        self.db.read(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Shop)?;
            let character = own_approved(tx, actor, character)?;
            find_offer(tx, offer)?.quote(tx, actor, &settings, character.as_ref(), count)
        })
    }

    pub fn buy(
        &self,
        actor: &Actor,
        offer: u64,
        character: Option<u64>,
        count: u64,
        confirmed: Quote,
    ) -> Result<()> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Shop)?;
            let character = own_approved(tx, actor, character)?;
            let character = character.as_ref();
            let mut listing = find_offer(tx, offer)?;
            let quote = listing.quote(tx, actor, &settings, character, count)?;
            quote.require_same(confirmed)?;

            let payer = owner(listing.currency.scope, actor.user, character)?;
            let receiver = owner(listing.scope(), actor.user, character)?;
            if let Some(stock) = &mut listing.offer.stock {
                *stock -= count;
            }
            tx.save(&listing.offer)?;
            let mut account = account(tx, actor.user)?;
            *account.purchases.entry(offer).or_default() += count;
            tx.save(&account)?;

            let cause = Cause {
                reason: MoveReason::Purchase,
                by: actor.user,
                quest: None,
                note: "",
            };
            let price = i64::try_from(quote.pay)?;
            let money = Good::Currency(listing.currency.id);
            move_goods(tx, payer, money, -price, cause)?;
            move_goods(
                tx,
                receiver,
                listing.offer.good,
                i64::try_from(count)?,
                cause,
            )
        })
    }

    /// Use up items of an own character, e.g. a potion.
    pub fn use_item(&self, actor: &Actor, character: u64, item: u64, count: u64) -> Result<()> {
        self.db.write(|tx| {
            require_feature(&load(tx)?, Feature::Shop)?;
            own_approved(tx, actor, Some(character))?;
            require(
                (1..=MAX_AMOUNT).contains(&count),
                "Die Anzahl ist ungültig.",
                "The number is invalid.",
            )?;
            let cause = Cause {
                reason: MoveReason::Used,
                by: actor.user,
                quest: None,
                note: "",
            };
            let owner = Owner::Character(character);
            move_goods(tx, owner, Good::Item(item), -i64::try_from(count)?, cause)
        })
    }
}
