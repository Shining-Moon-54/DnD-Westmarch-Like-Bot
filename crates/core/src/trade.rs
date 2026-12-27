//! Direct trading: one person offers goods to another person.
//!
//! NOTE: Offered goods leave their owner at once and are kept by the offer.
//! They cannot be spent twice, and every way to end an offer gives them to
//! exactly one side. Fees disappear.
use crate::{
    economy::{give, take, Good, MoveReason, Party, Stack},
    guild::{notify, now, refusal, require, require_feature, Actor, Guild, Time},
    settings::{load, Feature, Settings},
    store::{Read, Record, WriteTx},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Offers nobody answers give the goods back after a week.
const LIFETIME: Time = 7 * 24 * 3600;
/// Discord menus show at most 25 entries.
const MAX_OPEN: usize = 25;
/// So that nobody can fill up the list of another person alone.
const MAX_OPEN_BETWEEN_TWO: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trade {
    pub id: u64,
    pub from: Party,
    /// The only person who can accept.
    pub to: u64,
    /// Already taken from `from`.
    pub give: Stack,
    /// `None` for a gift.
    pub want: Option<Stack>,
    /// Percent kept from currencies, as it was when the offer was made.
    pub fee_percent: u32,
    pub expires: Time,
}

impl Record for Trade {
    const KIND: &'static str = "trade";
    fn id(&self) -> u64 {
        self.id
    }
}

/// What remains of a payment after the fee, which is rounded down.
/// Items have no fee, because they cannot be divided.
pub fn after_fee(stack: Stack, percent: u32) -> Stack {
    let fee = match stack.good {
        Good::Currency(_) => stack.amount * u64::from(percent) / 100,
        _ => 0,
    };
    Stack {
        amount: stack.amount - fee,
        ..stack
    }
}

fn missing() -> anyhow::Error {
    refusal(
        "Dieses Angebot gibt es nicht mehr.",
        "This offer no longer exists.",
    )
}

fn find(tx: &impl Read, id: u64) -> Result<Trade> {
    tx.find(id)?.ok_or_else(missing)
}

/// Give the goods back and remove the offer.
fn give_back(tx: &mut WriteTx, trade: &Trade) -> Result<()> {
    give(tx, trade.from, trade.give, MoveReason::Returned)?;
    tx.delete::<Trade>(trade.id)
}

/// Called when trading is switched off, so that nothing stays locked up.
pub(crate) fn give_back_all(tx: &mut WriteTx) -> Result<()> {
    for trade in tx.all::<Trade>()? {
        give_back(tx, &trade)?;
        notify(
            tx,
            trade.from.user,
            "Der Handel wurde ausgeschaltet. Dein Angebot ist aufgehoben, alles ist wieder bei dir.",
            "Trading was switched off. Your offer has ended and everything is back with you.",
        )?;
    }
    Ok(())
}

fn require_other_account(settings: &Settings, from: u64, to: u64) -> Result<()> {
    require(
        from != to || settings.trade_own_account,
        "Handel zwischen eigenen Charakteren ist auf diesem Server nicht erlaubt.",
        "Trading between your own characters is not allowed on this server.",
    )
}

/// Whether a character has offered something that nobody has accepted yet.
pub(crate) fn binds(tx: &impl Read, character: u64) -> Result<bool> {
    let trades: Vec<Trade> = tx.all()?;
    Ok(trades.iter().any(|t| t.from.character == Some(character)))
}

impl Guild {
    /// Offers made by or for the person.
    pub fn trades(&self, actor: &Actor) -> Result<Vec<Trade>> {
        let mut trades: Vec<Trade> = self.db.read(Read::all)?;
        trades.retain(|t| t.from.user == actor.user || t.to == actor.user);
        Ok(trades)
    }

    /// Offers of others look like missing ones.
    pub fn trade(&self, actor: &Actor, id: u64) -> Result<Trade> {
        let trades = self.trades(actor)?;
        trades.into_iter().find(|t| t.id == id).ok_or_else(missing)
    }

    pub fn offer_trade(
        &self,
        actor: &Actor,
        character: Option<u64>,
        to: u64,
        offered: Stack,
        want: Option<Stack>,
    ) -> Result<Trade> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Trade)?;
            require_other_account(&settings, actor.user, to)?;
            let from = Party::checked(tx, actor, character)?;
            for stack in [Some(offered), want].into_iter().flatten() {
                stack.require_tradable(tx)?;
                // The own character has to be known for both directions.
                from.owner(tx, stack.good)?;
            }
            let open = tx.all::<Trade>()?;
            let same_people = |t: &&Trade| t.from.user == actor.user && t.to == to;
            require(
                open.iter().filter(same_people).count() < MAX_OPEN_BETWEEN_TWO,
                "Du hast dieser Person schon 5 offene Angebote gemacht.",
                "You already have 5 open offers to this person.",
            )?;
            for user in [actor.user, to] {
                let count = open.iter().filter(|t| t.from.user == user || t.to == user);
                require(
                    count.count() < MAX_OPEN,
                    "Eine der beiden Personen hat schon zu viele offene Angebote.",
                    "One of the two people already has too many open offers.",
                )?;
            }
            take(tx, from, offered, MoveReason::Trade)?;
            let trade = Trade {
                id: tx.next_id::<Trade>()?,
                from,
                to,
                give: offered,
                want,
                fee_percent: settings.trade_fee_percent,
                expires: now() + LIFETIME,
            };
            tx.save(&trade)?;
            let user = actor.user;
            notify(
                tx,
                to,
                &format!(
                    "<@{user}> bietet dir einen Handel an. Du findest ihn im Menü unter „Handel“."
                ),
                &format!(
                    "<@{user}> offers you a trade. You can find it in the menu under \"Trading\"."
                ),
            )?;
            Ok(trade)
        })
    }

    /// Accept an offer. `character` receives and pays.
    ///
    /// NOTE: The offer is removed in the same transaction, so a second click
    /// finds nothing to accept.
    pub fn accept_trade(&self, actor: &Actor, id: u64, character: Option<u64>) -> Result<()> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Trade)?;
            let trade = find(tx, id)?;
            require(
                trade.to == actor.user && now() < trade.expires,
                "Dieses Angebot gibt es nicht mehr.",
                "This offer no longer exists.",
            )?;
            require_other_account(&settings, trade.from.user, actor.user)?;
            let receiver = Party::checked(tx, actor, character)?;
            let fee = trade.fee_percent;
            if let Some(want) = trade.want {
                take(tx, receiver, want, MoveReason::Trade)?;
                give(tx, trade.from, after_fee(want, fee), MoveReason::Trade)?;
            }
            give(tx, receiver, after_fee(trade.give, fee), MoveReason::Trade)?;
            tx.delete::<Trade>(id)?;
            let user = actor.user;
            notify(
                tx,
                trade.from.user,
                &format!("<@{user}> hat deinen Handel angenommen."),
                &format!("<@{user}> accepted your trade."),
            )
        })
    }

    /// Withdraw an own offer, or decline the offer of someone else.
    pub fn end_trade(&self, actor: &Actor, id: u64) -> Result<()> {
        self.db.write(|tx| {
            let trade = find(tx, id)?;
            require(
                [trade.from.user, trade.to].contains(&actor.user),
                "Dieses Angebot gibt es nicht mehr.",
                "This offer no longer exists.",
            )?;
            give_back(tx, &trade)?;
            let user = actor.user;
            if user == trade.from.user {
                return Ok(());
            }
            notify(
                tx,
                trade.from.user,
                &format!("<@{user}> hat deinen Handel abgelehnt. Alles ist wieder bei dir."),
                &format!("<@{user}> declined your trade. Everything is back with you."),
            )
        })
    }

    /// End offers nobody answered. Called regularly.
    pub(crate) fn expire_trades(&self, now: Time) -> Result<()> {
        let is_due = |t: &Trade| t.expires <= now;
        // Usually nothing is due, so avoid the slower write transaction.
        if !self.db.read(Read::all::<Trade>)?.iter().any(is_due) {
            return Ok(());
        }
        self.db.write(|tx| {
            for trade in tx.all::<Trade>()?.into_iter().filter(is_due) {
                give_back(tx, &trade)?;
                notify(
                    tx,
                    trade.from.user,
                    "Dein Handelsangebot ist abgelaufen. Alles ist wieder bei dir.",
                    "Your trade offer has expired. Everything is back with you.",
                )?;
            }
            Ok(())
        })
    }
}
