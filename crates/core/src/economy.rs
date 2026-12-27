//! Currencies, balances, inventory and exchange.
//!
//! People and characters own *goods*: amounts of a currency, items, and
//! additional character slots. Every change goes through `move_goods`.
use crate::{
    characters::{self, Character, CharacterStatus},
    guild::{
        account, now, refusal, require, require_feature, require_right, text, Account, Actor,
        Guild, Time,
    },
    settings::{load, Difficulty, Feature, Reward, Right, Settings},
    shop::Item,
    store::{Read, Record, WriteTx},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Discord menus show at most 25 entries, and a server needs only a few.
const MAX_CURRENCIES: usize = 25;
/// Far above sensible values, but products of two such numbers still fit.
pub(crate) const MAX_AMOUNT: u64 = 1_000_000_000;
const MAX_DECIMALS: u8 = 4;

/// Who owns something: the person with all characters, or a single character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Account,
    Character,
}

/// NOTE: Amounts are whole numbers of the smallest unit. `decimals` only
/// changes how they are shown, so nothing is ever lost by rounding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Currency {
    pub id: u64,
    pub name: String,
    /// Shown behind amounts, e.g. an emoji or `GP`.
    pub symbol: String,
    pub decimals: u8,
    pub scope: Scope,
    /// Only DMs earn and spend it. People who lose the role keep the balance.
    #[serde(default)]
    pub dm_only: bool,
    /// Whether people may give it to each other.
    #[serde(default)]
    pub tradable: bool,
    #[serde(default)]
    pub player_reward: Reward,
    /// Always paid to the account of the DM.
    #[serde(default)]
    pub dm_reward: Reward,
    /// Switched off instead of deleted, because balances refer to it.
    pub active: bool,
}

impl Record for Currency {
    const KIND: &'static str = "currency";
    fn id(&self) -> u64 {
        self.id
    }
}

impl Currency {
    /// `1250` with two decimals becomes `12.5 GP`.
    pub fn format(&self, amount: u64) -> String {
        format!("{} {}", self.format_number(amount), self.symbol)
    }

    pub fn format_number(&self, amount: u64) -> String {
        let unit = 10_u64.pow(self.decimals.into());
        let (whole, part) = (amount / unit, amount % unit);
        if part == 0 {
            return whole.to_string();
        }
        let part = format!("{part:0width$}", width = self.decimals.into());
        format!("{whole}.{}", part.trim_end_matches('0'))
    }

    /// The reverse of `format_number`; also understands a decimal comma.
    pub fn parse(&self, input: &str) -> Result<u64> {
        let input = input.trim().replace(',', ".");
        let (whole, part) = input.split_once('.').unwrap_or((&input, ""));
        let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
        let width = usize::from(self.decimals);
        let number = (digits(whole) && digits(part) && !whole.is_empty() && part.len() <= width)
            .then(|| format!("{whole}{part:0<width$}").parse::<u64>().ok());
        number
            .flatten()
            .filter(|n| *n <= MAX_AMOUNT)
            .ok_or_else(|| {
                refusal(
                    format!(
                        "Bitte einen Betrag mit höchstens {} Nachkommastellen eingeben.",
                        self.decimals
                    ),
                    format!(
                        "Please enter an amount with at most {} decimals.",
                        self.decimals
                    ),
                )
            })
    }

    fn check(&mut self) -> Result<()> {
        self.name = text(&self.name, 40, "Name", "Name")?;
        self.symbol = text(&self.symbol, 40, "Symbol", "Symbol")?;
        require(
            self.decimals <= MAX_DECIMALS,
            "Höchstens 4 Nachkommastellen.",
            "At most 4 decimals.",
        )?;
        let (players, dm) = (self.player_reward, self.dm_reward);
        let amounts = [
            players.per_quest,
            players.per_hour,
            dm.per_quest,
            dm.per_hour,
        ];
        require(
            amounts.iter().all(|a| *a <= MAX_AMOUNT),
            "Ein Betrag ist zu groß.",
            "An amount is too large.",
        )?;
        require(
            dm == Reward::default() || self.scope == Scope::Account,
            "DM-Belohnungen brauchen eine Währung, die zum Konto gehört.",
            "DM rewards need a currency that belongs to the account.",
        )?;
        require(
            players == Reward::default() || !self.dm_only,
            "Eine Währung nur für DMs kann keine Spielerbelohnung sein.",
            "A currency for DMs only cannot be a reward for players.",
        )?;
        require(
            !(self.tradable && self.dm_only),
            "Eine Währung nur für DMs ist nicht handelbar.",
            "A currency for DMs only cannot be traded.",
        )
    }
}

/// Something that can be owned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Good {
    Currency(u64),
    Item(u64),
    /// Place for one more character. Belongs to the account.
    Slot,
}

impl Good {
    /// ID of the currency or item.
    pub fn number(self) -> Option<u64> {
        match self {
            Self::Currency(id) | Self::Item(id) => Some(id),
            Self::Slot => None,
        }
    }
}

/// Everything one owner has. Part of `Account` and `Character`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Goods {
    pub currencies: BTreeMap<u64, u64>,
    pub items: BTreeMap<u64, u64>,
    pub slots: u64,
}

impl Goods {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn count(&self, good: Good) -> u64 {
        match good {
            Good::Currency(id) => self.currencies.get(&id).copied().unwrap_or(0),
            Good::Item(id) => self.items.get(&id).copied().unwrap_or(0),
            Good::Slot => self.slots,
        }
    }

    fn set(&mut self, good: Good, count: u64) {
        let (map, id) = match good {
            Good::Currency(id) => (&mut self.currencies, id),
            Good::Item(id) => (&mut self.items, id),
            Good::Slot => {
                self.slots = count;
                return;
            }
        };
        if count == 0 {
            map.remove(&id);
        } else {
            map.insert(id, count);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Account(u64),
    Character(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveReason {
    QuestReward,
    Exchange,
    Purchase,
    /// Used up by the player.
    Used,
    Trade,
    Auction,
    Crafting,
    /// Back from an offer, auction or bid without a result.
    Returned,
    Correction,
    /// A module with own code; the note begins with its name.
    Module,
}

/// One change of goods. Entries are only ever added, never changed or removed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Movement {
    pub id: u64,
    pub time: Time,
    /// The person, also if the goods belong to one of their characters.
    pub user: u64,
    pub character: Option<u64>,
    pub good: Good,
    pub amount: i64,
    /// What the owner has afterwards.
    pub balance: u64,
    pub reason: MoveReason,
    /// 0 if nobody was involved, only a timer of a module.
    pub by: u64,
    #[serde(default)]
    pub quest: Option<u64>,
    #[serde(default)]
    pub note: String,
}

impl Record for Movement {
    const KIND: &'static str = "movement";
    fn id(&self) -> u64 {
        self.id
    }
}

/// Why goods move, for the history.
#[derive(Clone, Copy)]
pub(crate) struct Cause<'a> {
    pub reason: MoveReason,
    pub by: u64,
    pub quest: Option<u64>,
    pub note: &'a str,
}

/// Give goods to an owner, or take them away with a negative amount.
///
/// NOTE: This is the only place where goods may change. It loads and saves
/// the owner itself, so do not save an `Account` or `Character` that was
/// loaded before the call; that would undo the change.
pub(crate) fn move_goods(
    tx: &mut WriteTx,
    owner: Owner,
    good: Good,
    amount: i64,
    cause: Cause,
) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    let change = |goods: &mut Goods| -> Result<u64> {
        let balance = goods.count(good).checked_add_signed(amount);
        let balance = balance
            .ok_or_else(|| refusal("Davon ist nicht genug da.", "There is not enough of that."))?;
        goods.set(good, balance);
        Ok(balance)
    };
    let (user, character, balance) = match owner {
        Owner::Account(user) => {
            let mut account = account(tx, user)?;
            let balance = change(&mut account.goods)?;
            tx.save(&account)?;
            (user, None, balance)
        }
        Owner::Character(id) => {
            let mut character = characters::find(tx, id)?;
            let balance = change(&mut character.goods)?;
            tx.save(&character)?;
            (character.owner, Some(id), balance)
        }
    };
    let movement = Movement {
        id: tx.next_id::<Movement>()?,
        time: now(),
        user,
        character,
        good,
        amount,
        balance,
        reason: cause.reason,
        by: cause.by,
        quest: cause.quest,
        note: cause.note.to_owned(),
    };
    tx.save(&movement)
}

/// An amount of something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stack {
    pub good: Good,
    pub amount: u64,
}

impl Stack {
    pub(crate) fn require_valid(self) -> Result<()> {
        require(
            (1..=MAX_AMOUNT).contains(&self.amount) && self.good != Good::Slot,
            "Die Menge ist ungültig.",
            "The amount is invalid.",
        )
    }

    /// May people give this to each other?
    pub(crate) fn require_tradable(self, tx: &impl Read) -> Result<()> {
        self.require_valid()?;
        let tradable = match self.good {
            Good::Currency(id) => {
                let currency = find_currency(tx, id)?;
                currency.tradable && currency.active
            }
            Good::Item(id) => Item::find(tx, id)?.tradable,
            Good::Slot => false,
        };
        require(
            tradable,
            "Das ist auf diesem Server nicht handelbar.",
            "This cannot be traded on this server.",
        )
    }
}

/// A person in a trade, an auction or while crafting, with the character
/// that gives and receives whatever belongs to characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Party {
    pub user: u64,
    pub character: Option<u64>,
}

impl Party {
    /// NOTE: The only way to create one from a request. The character must be
    /// approved and belong to the person.
    pub(crate) fn checked(tx: &impl Read, actor: &Actor, character: Option<u64>) -> Result<Self> {
        own_approved(tx, actor, character)?;
        Ok(Self {
            user: actor.user,
            character,
        })
    }

    /// The account or the character, depending on the kind of good.
    pub(crate) fn owner(self, tx: &impl Read, good: Good) -> Result<Owner> {
        match (good_scope(tx, good)?, self.character) {
            (Scope::Account, _) => Ok(Owner::Account(self.user)),
            (Scope::Character, Some(character)) => Ok(Owner::Character(character)),
            (Scope::Character, None) => Err(choose_character()),
        }
    }
}

pub(crate) fn good_scope(tx: &impl Read, good: Good) -> Result<Scope> {
    Ok(match good {
        Good::Currency(id) => find_currency(tx, id)?.scope,
        Good::Item(id) => Item::find(tx, id)?.scope,
        Good::Slot => Scope::Account,
    })
}

fn choose_character() -> anyhow::Error {
    refusal(
        "Bitte einen Charakter wählen.",
        "Please choose a character.",
    )
}

fn move_stack(
    tx: &mut WriteTx,
    party: Party,
    good: Good,
    amount: i64,
    reason: MoveReason,
) -> Result<()> {
    let owner = party.owner(tx, good)?;
    let cause = Cause {
        reason,
        by: party.user,
        quest: None,
        note: "",
    };
    move_goods(tx, owner, good, amount, cause)
}

pub(crate) fn give(tx: &mut WriteTx, to: Party, stack: Stack, reason: MoveReason) -> Result<()> {
    move_stack(tx, to, stack.good, i64::try_from(stack.amount)?, reason)
}

pub(crate) fn take(tx: &mut WriteTx, from: Party, stack: Stack, reason: MoveReason) -> Result<()> {
    move_stack(tx, from, stack.good, -i64::try_from(stack.amount)?, reason)
}

/// What an exchange or a purchase costs and brings.
///
/// NOTE: The player confirms exactly these numbers. If the price or the
/// balance is different when the confirmation arrives, it is refused. Because
/// paying changes the balance, a repeated click cannot pay twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quote {
    pub pay: u64,
    pub receive: u64,
    /// Balance before paying.
    pub balance: u64,
}

impl Quote {
    pub(crate) fn require_same(self, confirmed: Self) -> Result<()> {
        require(
            self == confirmed,
            "Preis oder Guthaben haben sich inzwischen geändert. Bitte noch einmal ansehen.",
            "The price or your balance has changed meanwhile. Please look again.",
        )
    }
}

/// Permission to turn one currency into another, in this direction only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeRule {
    pub id: u64,
    pub from: u64,
    pub to: u64,
    /// The person pays `give` and receives `get`, any number of times.
    /// Whole steps only, so there is nothing to round.
    pub give: u64,
    pub get: u64,
    /// Added to `get` for every level of the chosen character.
    #[serde(default)]
    pub get_per_level: u64,
    /// Paid once per exchange, in the currency given.
    #[serde(default)]
    pub fee: u64,
    #[serde(default)]
    pub min_level: Option<u8>,
    pub active: bool,
}

impl Record for ExchangeRule {
    const KIND: &'static str = "exchange-rule";
    fn id(&self) -> u64 {
        self.id
    }
}

/// An exchange rule with its currencies, for showing it.
#[derive(Clone, Debug)]
pub struct Exchange {
    pub rule: ExchangeRule,
    pub from: Currency,
    pub to: Currency,
}

impl Exchange {
    fn load(tx: &impl Read, rule: ExchangeRule) -> Result<Self> {
        Ok(Self {
            from: find_currency(tx, rule.from)?,
            to: find_currency(tx, rule.to)?,
            rule,
        })
    }

    /// Whether the person has to choose one of their characters.
    pub fn needs_character(&self) -> bool {
        self.rule.get_per_level > 0
            || self.rule.min_level.is_some()
            || self.from.scope == Scope::Character
            || self.to.scope == Scope::Character
    }

    fn is_available(&self) -> bool {
        self.rule.active && self.from.active && self.to.active
    }

    fn quote(
        &self,
        tx: &impl Read,
        actor: &Actor,
        settings: &Settings,
        character: Option<&Character>,
        steps: u64,
    ) -> Result<Quote> {
        require(
            self.is_available(),
            "Dieser Umtausch ist nicht verfügbar.",
            "This exchange is not available.",
        )?;
        require_may_spend(actor, settings, &self.from)?;
        require(
            (1..=1000).contains(&steps),
            "Bitte eine Anzahl von 1 bis 1000 wählen.",
            "Please choose a number from 1 to 1000.",
        )?;
        require_min_level(self.rule.min_level, character)?;
        let level = character.map_or(0, |c| u64::from(c.level));
        let owner = owner(self.from.scope, actor.user, character)?;
        Ok(Quote {
            pay: self.rule.give * steps + self.rule.fee,
            receive: (self.rule.get + self.rule.get_per_level * level) * steps,
            balance: goods(tx, owner)?.count(Good::Currency(self.from.id)),
        })
    }
}

/// People choose goods by typing their name, so it must be unique. Older
/// duplicates stay usable until someone renames them.
pub(crate) fn require_unused_name(tx: &impl Read, name: &str, own: Good) -> Result<()> {
    let name = name.to_lowercase();
    let currencies = tx.all::<Currency>()?.into_iter();
    let currencies = currencies.map(|c| (Good::Currency(c.id), c.name));
    let items = tx.all::<Item>()?.into_iter();
    let items = items.map(|i| (Good::Item(i.id), i.text.name));
    let mut others = currencies.chain(items);
    require(
        !others.any(|(good, other)| good != own && other.to_lowercase() == name),
        "Eine Währung oder ein Gegenstand heißt schon so.",
        "A currency or an item already has this name.",
    )
}

pub(crate) fn require_may_spend(
    actor: &Actor,
    settings: &Settings,
    currency: &Currency,
) -> Result<()> {
    require(
        !currency.dm_only || actor.is_dm(settings),
        "Diese Währung können nur DMs einlösen.",
        "Only DMs can spend this currency.",
    )
}

pub(crate) fn require_min_level(min: Option<u8>, character: Option<&Character>) -> Result<()> {
    match min {
        Some(min) if character.is_none_or(|c| c.level < min) => Err(refusal(
            format!("Dafür braucht der Charakter mindestens Level {min}."),
            format!("The character needs at least level {min} for this."),
        )),
        _ => Ok(()),
    }
}

/// The owner of goods with this scope.
pub(crate) fn owner(scope: Scope, user: u64, character: Option<&Character>) -> Result<Owner> {
    match (scope, character) {
        (Scope::Account, _) => Ok(Owner::Account(user)),
        (Scope::Character, Some(character)) => Ok(Owner::Character(character.id)),
        (Scope::Character, None) => Err(choose_character()),
    }
}

pub(crate) fn goods(tx: &impl Read, owner: Owner) -> Result<Goods> {
    Ok(match owner {
        Owner::Account(user) => account(tx, user)?.goods,
        Owner::Character(id) => characters::find(tx, id)?.goods,
    })
}

pub(crate) fn find_currency(tx: &impl Read, id: u64) -> Result<Currency> {
    tx.find(id)?.ok_or_else(|| {
        refusal(
            "Diese Währung gibt es nicht.",
            "This currency does not exist.",
        )
    })
}

fn find_rule(tx: &impl Read, id: u64) -> Result<Exchange> {
    let rule = tx.find(id)?.ok_or_else(|| {
        refusal(
            "Diesen Umtausch gibt es nicht.",
            "This exchange does not exist.",
        )
    })?;
    Exchange::load(tx, rule)
}

/// The chosen character; it must be approved and belong to the person.
pub(crate) fn own_approved(
    tx: &impl Read,
    actor: &Actor,
    id: Option<u64>,
) -> Result<Option<Character>> {
    let Some(id) = id else { return Ok(None) };
    let character = characters::find_own(tx, actor, id)?;
    require(
        character.status == CharacterStatus::Approved,
        "Der Charakter ist nicht freigegeben.",
        "The character is not approved.",
    )?;
    Ok(Some(character))
}

/// What one completed quest paid in a currency, to each person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paid {
    pub currency: u64,
    pub player: u64,
    pub dm: u64,
}

/// A completed quest, as far as rewards are concerned.
pub(crate) struct Completion<'a> {
    pub quest: u64,
    pub by: u64,
    pub dm: u64,
    /// Users with the character they played.
    pub players: &'a [(u64, u64)],
    pub difficulty: Difficulty,
    pub minutes: u32,
}

/// Pay the rewards of all active currencies.
pub(crate) fn pay_rewards(
    tx: &mut WriteTx,
    settings: &Settings,
    done: &Completion,
) -> Result<Vec<Paid>> {
    if !settings.has(Feature::Economy) {
        return Ok(Vec::new());
    }
    let cause = Cause {
        reason: MoveReason::QuestReward,
        by: done.by,
        quest: Some(done.quest),
        note: "",
    };
    let mut paid = Vec::new();
    for currency in tx.all::<Currency>()?.into_iter().filter(|c| c.active) {
        let amount = |reward| settings.reward(reward, done.difficulty, done.minutes);
        let (player, dm) = (amount(currency.player_reward), amount(currency.dm_reward));
        let good = Good::Currency(currency.id);
        for (user, character) in done.players {
            let owner = match currency.scope {
                Scope::Account => Owner::Account(*user),
                Scope::Character => Owner::Character(*character),
            };
            move_goods(tx, owner, good, i64::try_from(player)?, cause)?;
        }
        move_goods(tx, Owner::Account(done.dm), good, i64::try_from(dm)?, cause)?;
        if player > 0 || dm > 0 {
            paid.push(Paid {
                currency: currency.id,
                player,
                dm,
            });
        }
    }
    Ok(paid)
}

fn require_admin(actor: &Actor) -> Result<()> {
    require(
        actor.admin,
        "Währungen und Kurse legen nur Administratoren fest.",
        "Only administrators define currencies and rates.",
    )
}

impl Guild {
    /// All currencies, also those that are switched off.
    pub fn currencies(&self) -> Result<Vec<Currency>> {
        self.db.read(Read::all)
    }

    pub fn currency(&self, id: u64) -> Result<Currency> {
        self.db.read(|tx| find_currency(tx, id))
    }

    /// Create a currency (ID 0) or change an existing one.
    pub fn save_currency(&self, actor: &Actor, mut currency: Currency) -> Result<Currency> {
        self.db.write(|tx| {
            require_feature(&load(tx)?, Feature::Economy)?;
            require_admin(actor)?;
            currency.check()?;
            if currency.id == 0 {
                require(
                    tx.all::<Currency>()?.len() < MAX_CURRENCIES,
                    "Mehr als 25 Währungen sind nicht möglich.",
                    "More than 25 currencies are not possible.",
                )?;
                currency.id = tx.next_id::<Currency>()?;
                require_unused_name(tx, &currency.name, Good::Currency(currency.id))?;
            } else {
                let old = find_currency(tx, currency.id)?;
                // Existing balances would change their value or their owner.
                require(
                    (old.scope, old.decimals) == (currency.scope, currency.decimals),
                    "Zugehörigkeit und Nachkommastellen lassen sich nicht mehr ändern.",
                    "Ownership and decimals can no longer be changed.",
                )?;
                if old.name != currency.name {
                    require_unused_name(tx, &currency.name, Good::Currency(currency.id))?;
                }
            }
            tx.save(&currency)?;
            Ok(currency)
        })
    }

    /// Exchanges the person can use, or all of them for administrators.
    pub fn exchanges(&self, actor: &Actor, all: bool) -> Result<Vec<Exchange>> {
        self.db.read(|tx| {
            let settings = load(tx)?;
            let rules = tx.all::<ExchangeRule>()?.into_iter();
            let exchanges: Result<Vec<_>> = rules.map(|rule| Exchange::load(tx, rule)).collect();
            let mut exchanges = exchanges?;
            exchanges.retain(|e| {
                let usable = e.is_available() && (!e.from.dm_only || actor.is_dm(&settings));
                usable || all && actor.admin
            });
            Ok(exchanges)
        })
    }

    pub fn exchange_rule(&self, id: u64) -> Result<Exchange> {
        self.db.read(|tx| find_rule(tx, id))
    }

    /// Create an exchange rule (ID 0) or change an existing one.
    pub fn save_exchange_rule(&self, actor: &Actor, mut rule: ExchangeRule) -> Result<Exchange> {
        self.db.write(|tx| {
            require_feature(&load(tx)?, Feature::Economy)?;
            require_admin(actor)?;
            require(
                rule.from != rule.to,
                "Bitte zwei verschiedene Währungen wählen.",
                "Please choose two different currencies.",
            )?;
            require(
                rule.give > 0 && rule.get + rule.get_per_level > 0,
                "Beide Seiten des Umtauschs brauchen einen Betrag.",
                "Both sides of the exchange need an amount.",
            )?;
            let amounts = [rule.give, rule.get, rule.get_per_level, rule.fee];
            require(
                amounts.iter().all(|a| *a <= MAX_AMOUNT),
                "Ein Betrag ist zu groß.",
                "An amount is too large.",
            )?;
            if rule.id == 0 {
                require(
                    tx.all::<ExchangeRule>()?.len() < MAX_CURRENCIES,
                    "Mehr als 25 Umtauschregeln sind nicht möglich.",
                    "More than 25 exchange rules are not possible.",
                )?;
                rule.id = tx.next_id::<ExchangeRule>()?;
            } else {
                find_rule(tx, rule.id)?;
            }
            tx.save(&rule)?;
            Exchange::load(tx, rule)
        })
    }

    /// Price and result, without changing anything.
    pub fn quote_exchange(
        &self,
        actor: &Actor,
        rule: u64,
        character: Option<u64>,
        steps: u64,
    ) -> Result<Quote> {
        self.db.read(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Economy)?;
            let character = own_approved(tx, actor, character)?;
            find_rule(tx, rule)?.quote(tx, actor, &settings, character.as_ref(), steps)
        })
    }

    pub fn exchange(
        &self,
        actor: &Actor,
        rule: u64,
        character: Option<u64>,
        steps: u64,
        confirmed: Quote,
    ) -> Result<()> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Economy)?;
            let character = own_approved(tx, actor, character)?;
            let character = character.as_ref();
            let exchange = find_rule(tx, rule)?;
            let quote = exchange.quote(tx, actor, &settings, character, steps)?;
            quote.require_same(confirmed)?;
            let cause = Cause {
                reason: MoveReason::Exchange,
                by: actor.user,
                quest: None,
                note: "",
            };
            let (from, to) = (&exchange.from, &exchange.to);
            let payer = owner(from.scope, actor.user, character)?;
            let receiver = owner(to.scope, actor.user, character)?;
            let (pay, receive) = (i64::try_from(quote.pay)?, i64::try_from(quote.receive)?);
            move_goods(tx, payer, Good::Currency(from.id), -pay, cause)?;
            move_goods(tx, receiver, Good::Currency(to.id), receive, cause)
        })
    }

    /// The latest changes of a person and their characters, newest first.
    /// Others are visible to moderators only.
    pub fn movements(&self, actor: &Actor, user: u64, limit: usize) -> Result<Vec<Movement>> {
        self.db.read(|tx| {
            if actor.user != user {
                require_right(actor, &load(tx)?, Right::CorrectAccounts)?;
            }
            tx.latest(limit, |m: &Movement| m.user == user)
        })
    }

    /// The account of another person, for moderators.
    pub fn account_of(&self, actor: &Actor, user: u64) -> Result<Account> {
        self.db.read(|tx| {
            require_right(actor, &load(tx)?, Right::CorrectAccounts)?;
            account(tx, user)
        })
    }

    /// Give or take goods by hand, with a reason that stays in the history.
    pub fn correct_goods(
        &self,
        actor: &Actor,
        owner: Owner,
        good: Good,
        amount: i64,
        note: &str,
    ) -> Result<()> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Economy)?;
            require_right(actor, &settings, Right::CorrectAccounts)?;
            let note = text(note, 200, "Begründung", "Reason")?;
            require(
                amount != 0 && amount.unsigned_abs() <= MAX_AMOUNT,
                "Der Betrag ist ungültig.",
                "The amount is invalid.",
            )?;
            let scope = good_scope(tx, good)?;
            let given = match owner {
                Owner::Account(_) => Scope::Account,
                Owner::Character(_) => Scope::Character,
            };
            require(
                scope == given,
                "Das gehört zum Konto statt zum Charakter oder umgekehrt.",
                "This belongs to the account instead of the character, or vice versa.",
            )?;
            let cause = Cause {
                reason: MoveReason::Correction,
                by: actor.user,
                quest: None,
                note: &note,
            };
            move_goods(tx, owner, good, amount, cause)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_survive_editing() {
        let mut currency = Currency {
            id: 1,
            name: "Gold".into(),
            symbol: "GP".into(),
            decimals: 2,
            scope: Scope::Account,
            dm_only: false,
            tradable: false,
            player_reward: Reward::default(),
            dm_reward: Reward::default(),
            active: true,
        };
        for (text, amount) in [("12.5", 1250), ("0.05", 5), ("7", 700)] {
            assert_eq!(currency.parse(text).unwrap(), amount);
            assert_eq!(currency.format_number(amount), text);
        }
        assert_eq!(currency.parse("3,25").unwrap(), 325);
        for wrong in [
            "",
            "-1",
            "1.234",
            "x",
            "+5",
            "1.2.3",
            "99999999999999999999",
        ] {
            assert!(currency.parse(wrong).is_err(), "{wrong}");
        }
        currency.decimals = 0;
        assert_eq!(currency.format(5), "5 GP");
        assert!(currency.parse("1.5").is_err());
    }
}
