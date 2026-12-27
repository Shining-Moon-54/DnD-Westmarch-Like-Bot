//! Auction house: items for the highest bid.
//!
//! NOTE: The auction keeps the items and the money of the highest bidder.
//! Both leave their owners at once, so neither can be spent twice. Every way
//! to end an auction hands them out exactly once and removes the auction.
use crate::{
    economy::{give, take, Good, MoveReason, Party, Stack},
    guild::{notify, now, refusal, require, require_feature, Actor, Guild, Time},
    settings::{load, Feature, Right, Settings},
    shop::Item,
    store::{Read, Record, WriteTx},
    trade::after_fee,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};

const HOUR: Time = 3600;
const MAX_PER_USER: usize = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bid {
    pub by: Party,
    pub amount: u64,
    pub time: Time,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Auction {
    pub id: u64,
    pub seller: Party,
    /// Already taken from the seller.
    pub goods: Stack,
    /// Name of the item for messages.
    pub name: String,
    pub currency: u64,
    pub start_price: u64,
    /// Ends the auction at once for this price.
    pub buyout: Option<u64>,
    /// Percent of the price, as it was when the auction began.
    pub fee_percent: u32,
    pub ends: Time,
    /// Oldest first. Only the last one holds money.
    #[serde(default)]
    pub bids: Vec<Bid>,
}

impl Record for Auction {
    const KIND: &'static str = "auction";
    fn id(&self) -> u64 {
        self.id
    }
}

/// What the seller decides.
#[derive(Clone, Copy, Debug)]
pub struct NewAuction {
    pub goods: Stack,
    pub currency: u64,
    pub start_price: u64,
    pub buyout: Option<u64>,
    pub hours: u32,
}

impl Auction {
    pub fn highest(&self) -> Option<&Bid> {
        self.bids.last()
    }

    /// The smallest bid that is currently accepted.
    pub fn minimum(&self, settings: &Settings) -> u64 {
        self.highest().map_or(self.start_price, |bid| {
            let step = bid.amount * u64::from(settings.auction_step_percent) / 100;
            bid.amount + step.max(1)
        })
    }

    fn money(&self, amount: u64) -> Stack {
        Stack {
            good: Good::Currency(self.currency),
            amount,
        }
    }

    fn return_highest_bid(&self, tx: &mut WriteTx) -> Result<Option<u64>> {
        let Some(bid) = self.highest() else {
            return Ok(None);
        };
        give(tx, bid.by, self.money(bid.amount), MoveReason::Returned)?;
        Ok(Some(bid.by.user))
    }

    /// Hand over goods and money, or return the goods if nobody has bid.
    fn settle(&self, tx: &mut WriteTx) -> Result<()> {
        let name = &self.name;
        tx.delete::<Self>(self.id)?;
        let Some(bid) = self.highest() else {
            give(tx, self.seller, self.goods, MoveReason::Returned)?;
            return notify(
                tx,
                self.seller.user,
                &format!("Niemand hat auf **{name}** geboten. Du hast es zurück."),
                &format!("Nobody bid on **{name}**. You have it back."),
            );
        };
        give(tx, bid.by, self.goods, MoveReason::Auction)?;
        let price = after_fee(self.money(bid.amount), self.fee_percent);
        give(tx, self.seller, price, MoveReason::Auction)?;
        notify(
            tx,
            bid.by.user,
            &format!("Du hast **{name}** ersteigert! 🎉"),
            &format!("You won the auction for **{name}**! 🎉"),
        )?;
        notify(
            tx,
            self.seller.user,
            &format!("**{name}** ist verkauft. Der Erlös ist auf deinem Konto oder Charakter."),
            &format!("**{name}** is sold. You have received the money."),
        )
    }

    /// End without a sale: everyone gets back what is theirs.
    fn cancel(&self, tx: &mut WriteTx) -> Result<()> {
        let bidder = self.return_highest_bid(tx)?;
        give(tx, self.seller, self.goods, MoveReason::Returned)?;
        tx.delete::<Self>(self.id)?;
        let name = &self.name;
        for user in [Some(self.seller.user), bidder].into_iter().flatten() {
            notify(
                tx,
                user,
                &format!("Die Auktion für **{name}** wurde abgebrochen. Du hast alles zurück."),
                &format!("The auction for **{name}** was cancelled. You have everything back."),
            )?;
        }
        Ok(())
    }
}

/// Called when the auction house is switched off.
pub(crate) fn cancel_all(tx: &mut WriteTx) -> Result<()> {
    for auction in tx.all::<Auction>()? {
        auction.cancel(tx)?;
    }
    Ok(())
}

fn find(tx: &impl Read, id: u64) -> Result<Auction> {
    tx.find(id)?
        .ok_or_else(|| refusal("Diese Auktion ist beendet.", "This auction has ended."))
}

/// Whether a character sells something or holds the highest bid. Lower bids
/// have already been returned.
pub(crate) fn binds(tx: &impl Read, character: u64) -> Result<bool> {
    let is_party = |party: &Party| party.character == Some(character);
    let mut auctions = tx.all::<Auction>()?.into_iter();
    Ok(auctions.any(|a| is_party(&a.seller) || a.highest().is_some_and(|b| is_party(&b.by))))
}

impl Guild {
    /// Running auctions, those ending soon first.
    pub fn auctions(&self) -> Result<Vec<Auction>> {
        let mut auctions: Vec<Auction> = self.db.read(Read::all)?;
        auctions.sort_by_key(|a| (a.ends, a.id));
        Ok(auctions)
    }

    pub fn auction(&self, id: u64) -> Result<Auction> {
        self.db.read(|tx| find(tx, id))
    }

    pub fn start_auction(
        &self,
        actor: &Actor,
        character: Option<u64>,
        new: NewAuction,
    ) -> Result<Auction> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Auctions)?;
            let Good::Item(item) = new.goods.good else {
                return Err(refusal(
                    "Versteigern lassen sich nur Gegenstände.",
                    "Only items can be auctioned.",
                ));
            };
            let price = Stack {
                good: Good::Currency(new.currency),
                amount: new.start_price,
            };
            let seller = Party::checked(tx, actor, character)?;
            for stack in [new.goods, price] {
                stack.require_tradable(tx)?;
                seller.owner(tx, stack.good)?;
            }
            if let Some(buyout) = new.buyout {
                Stack {
                    amount: buyout,
                    ..price
                }
                .require_tradable(tx)?;
                require(
                    buyout >= new.start_price,
                    "Der Sofortkauf darf nicht billiger sein als der Startpreis.",
                    "The buyout must not be cheaper than the start price.",
                )?;
            }
            let longest = settings.auction_max_hours;
            if !(1..=longest).contains(&new.hours) {
                return Err(refusal(
                    format!("Eine Auktion dauert 1 bis {longest} Stunden."),
                    format!("An auction takes 1 to {longest} hours."),
                ));
            }
            let own = tx.all::<Auction>()?.into_iter();
            require(
                own.filter(|a| a.seller.user == actor.user).count() < MAX_PER_USER,
                "Du hast schon zu viele laufende Auktionen.",
                "You already have too many running auctions.",
            )?;
            take(tx, seller, new.goods, MoveReason::Auction)?;
            let auction = Auction {
                id: tx.next_id::<Auction>()?,
                seller,
                goods: new.goods,
                name: Item::find(tx, item)?.text.name,
                currency: new.currency,
                start_price: new.start_price,
                buyout: new.buyout,
                fee_percent: settings.auction_fee_percent,
                ends: now() + Time::from(new.hours) * HOUR,
                bids: Vec::new(),
            };
            tx.save(&auction)?;
            Ok(auction)
        })
    }

    /// Bid on an auction. A bid that reaches the buyout price wins at once
    /// and pays only that price.
    pub fn bid(
        &self,
        actor: &Actor,
        id: u64,
        character: Option<u64>,
        amount: u64,
    ) -> Result<Option<Auction>> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Auctions)?;
            let mut auction = find(tx, id)?;
            require(
                now() < auction.ends,
                "Diese Auktion ist beendet.",
                "This auction has ended.",
            )?;
            require(
                auction.seller.user != actor.user || settings.auction_own_account,
                "Auf eigene Auktionen kannst du nicht bieten.",
                "You cannot bid on your own auctions.",
            )?;
            let bidder = Party::checked(tx, actor, character)?;
            // The winner must be able to receive the goods later.
            bidder.owner(tx, auction.goods.good)?;
            let bought = auction.buyout.filter(|price| amount >= *price);
            require(
                bought.is_some() || amount >= auction.minimum(&settings),
                "Dein Gebot ist zu niedrig. Vielleicht hat inzwischen jemand mehr geboten.",
                "Your bid is too low. Someone may have bid more meanwhile.",
            )?;
            // NOTE: Return the old bid first. Whoever raises their own bid
            // needs only the difference.
            let outbid = auction.return_highest_bid(tx)?;
            let amount = bought.unwrap_or(amount);
            take(tx, bidder, auction.money(amount), MoveReason::Auction)?;
            auction.bids.push(Bid {
                by: bidder,
                amount,
                time: now(),
            });
            if let Some(user) = outbid.filter(|user| *user != actor.user) {
                let name = &auction.name;
                notify(
                    tx,
                    user,
                    &format!("Du wurdest bei **{name}** überboten. Dein Gebot hast du zurück."),
                    &format!("You were outbid on **{name}**. Your bid is back with you."),
                )?;
            }
            if bought.is_some() {
                auction.settle(tx)?;
                return Ok(None);
            }
            tx.save(&auction)?;
            Ok(Some(auction))
        })
    }

    /// Sellers can cancel until the first bid, moderators always.
    pub fn cancel_auction(&self, actor: &Actor, id: u64) -> Result<()> {
        self.db.write(|tx| {
            let auction = find(tx, id)?;
            let unsold = auction.seller.user == actor.user && auction.bids.is_empty();
            require(
                unsold || actor.may(&load(tx)?, Right::CancelAuctions),
                "Eine eigene Auktion lässt sich nur bis zum ersten Gebot abbrechen.",
                "You can cancel your own auction only until the first bid.",
            )?;
            auction.cancel(tx)
        })
    }

    /// Settle auctions that have ended. Called regularly.
    pub(crate) fn finish_auctions(&self, now: Time) -> Result<()> {
        let is_due = |a: &Auction| a.ends <= now;
        // Usually nothing is due, so avoid the slower write transaction.
        if !self.db.read(Read::all::<Auction>)?.iter().any(is_due) {
            return Ok(());
        }
        self.db.write(|tx| {
            for auction in tx.all::<Auction>()?.into_iter().filter(is_due) {
                auction.settle(tx)?;
            }
            Ok(())
        })
    }
}
