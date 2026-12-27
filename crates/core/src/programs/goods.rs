//! Currencies and items for programs.
//!
//! NOTE: A program can give to everybody, but take only from the person who has
//! just clicked. So it can never empty the account of somebody who is absent.
use super::Call;
use crate::{
    characters::{self, CharacterStatus},
    economy::{find_currency, move_goods, Cause, Currency, Good, MoveReason, Owner, Party, Stack},
    guild::{account, Actor},
    modules::Permission,
    settings::Feature,
    shop::Item,
    store::{Read, WriteTx},
};
use anyhow::{ensure, Result};
use serde_json::{json, Value};

/// A change that is made when the program has finished.
pub(super) struct Move {
    owner: Owner,
    good: Good,
    amount: i64,
    note: String,
}

/// NOTE: `move_goods` refuses negative balances. Somebody may have spent the
/// same goods since `take` has looked.
pub(super) fn save(tx: &mut WriteTx, by: u64, moves: Vec<Move>) -> Result<()> {
    for change in moves {
        let cause = Cause {
            reason: MoveReason::Module,
            by,
            quest: None,
            note: &change.note,
        };
        move_goods(tx, change.owner, change.good, change.amount, cause)?;
    }
    Ok(())
}

impl Call {
    fn require_feature(&self, feature: Feature) -> Result<()> {
        ensure!(
            self.settings.has(feature),
            "\"{}\" is switched off on this server",
            feature.id()
        );
        Ok(())
    }

    /// Switched off currencies are left out.
    pub(super) fn currencies(&self) -> Result<Value> {
        self.require(Permission::Economy)?;
        self.require_feature(Feature::Economy)?;
        let currencies: Vec<Currency> = self.guild.db.read(Read::all)?;
        let currencies = currencies.iter().filter(|c| c.active).map(|c| {
            json!({
                "id": c.id,
                "name": c.name,
                "symbol": c.symbol,
                "decimals": c.decimals,
                "scope": c.scope,
                "dm_only": c.dm_only,
            })
        });
        Ok(currencies.collect())
    }

    pub(super) fn items(&self) -> Result<Value> {
        self.require(Permission::Economy)?;
        self.require_feature(Feature::Shop)?;
        let items: Vec<Item> = self.guild.db.read(Read::all)?;
        let items = items.iter().map(|item| {
            json!({
                "id": item.id,
                "name": item.text.name,
                "category": item.text.category,
                "rarity": item.text.rarity,
                "scope": item.scope,
            })
        });
        Ok(items.collect())
    }

    /// What the person owns. NOTE: Nobody else, because balances are private.
    pub(super) fn goods(&self, character: Option<u64>) -> Result<Value> {
        self.require(Permission::Economy)?;
        self.require_feature(Feature::Economy)?;
        let actor = &self.actor;
        let owner = match character {
            Some(id) => Owner::Character(id),
            None => Owner::Account(actor.user),
        };
        let goods = self.guild.db.read(|tx| match character {
            Some(id) => Ok(characters::find_own(tx, actor, id)?.goods),
            None => Ok(account(tx, actor.user)?.goods),
        })?;
        // Changes of this request count as well.
        let list = |goods: &std::collections::BTreeMap<u64, u64>, kind: fn(u64) -> Good| {
            let mut found = goods.clone();
            for change in self.moves.iter().filter(|m| m.owner == owner) {
                if let Some(id) = change.good.number().filter(|id| kind(*id) == change.good) {
                    let count = found.entry(id).or_default();
                    *count = count.saturating_add_signed(change.amount);
                }
            }
            found.retain(|_, count| *count > 0);
            found
        };
        Ok(json!({
            "currencies": list(&goods.currencies, Good::Currency),
            "items": list(&goods.items, Good::Item),
        }))
    }

    /// Check a change and find out whether it belongs to the account or to the
    /// character. Returns the owner and what they have in the database.
    fn owner(&self, party: Party, stack: Stack, spends: bool) -> Result<(Owner, u64)> {
        self.require(Permission::Goods)?;
        self.require_feature(match stack.good {
            Good::Item(_) => Feature::Shop,
            _ => Feature::Economy,
        })?;
        stack.require_valid()?;
        self.guild.db.read(|tx| {
            if let Some(id) = party.character {
                let character = characters::find(tx, id)?;
                ensure!(
                    character.owner == party.user && character.status == CharacterStatus::Approved,
                    "The character is not approved or belongs to somebody else"
                );
            }
            if let Good::Currency(id) = stack.good {
                let currency = find_currency(tx, id)?;
                ensure!(currency.active, "The currency is switched off");
                ensure!(
                    !(spends && currency.dm_only) || self.actor.is_dm(&self.settings),
                    "Only DMs can spend this currency"
                );
            }
            let owner = party.owner(tx, stack.good)?;
            let goods = match owner {
                Owner::Account(user) => account(tx, user)?.goods,
                Owner::Character(id) => characters::find(tx, id)?.goods,
            };
            Ok((owner, goods.count(stack.good)))
        })
    }

    pub(super) fn give(
        &mut self,
        user: u64,
        character: Option<u64>,
        good: Good,
        amount: u64,
        note: &str,
    ) -> Result<Value> {
        ensure!(user != 0, "Invalid user");
        let party = Party { user, character };
        let (owner, _) = self.owner(party, Stack { good, amount }, false)?;
        self.push_move(owner, good, i64::try_from(amount)?, note)?;
        Ok(Value::Null)
    }

    /// `true` if it was enough; otherwise nothing changes.
    pub(super) fn take(
        &mut self,
        character: Option<u64>,
        good: Good,
        amount: u64,
        note: &str,
    ) -> Result<Value> {
        ensure!(!self.by_timer, "Nobody is there to pay");
        let Actor { user, .. } = self.actor;
        let party = Party { user, character };
        let (owner, balance) = self.owner(party, Stack { good, amount }, true)?;
        let moves = self.moves.iter();
        let moves = moves.filter(|m| m.owner == owner && m.good == good);
        let balance = balance.saturating_add_signed(moves.map(|m| m.amount).sum());
        if balance < amount {
            return Ok(json!(false));
        }
        self.push_move(owner, good, -i64::try_from(amount)?, note)?;
        Ok(json!(true))
    }

    /// The history of the person shows which module it was.
    fn push_move(&mut self, owner: Owner, good: Good, amount: i64, note: &str) -> Result<()> {
        ensure!(note.chars().count() <= 100, "The note is too long");
        let note = match note.trim() {
            "" => self.title.clone(),
            note => format!("{}: {note}", self.title),
        };
        self.moves.push(Move {
            owner,
            good,
            amount,
            note,
        });
        Ok(())
    }
}
