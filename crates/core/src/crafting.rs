//! Crafting: characters turn goods into items, which takes time.
//!
//! Downtime needs no rules of its own: an operator can create a currency for
//! it, reward it for quests, and use it as an ingredient.
use crate::{
    economy::{
        find_currency, give, good_scope, goods, require_may_spend, require_min_level, take, Good,
        MoveReason, Party, Quote, Stack,
    },
    guild::{notify, now, refusal, require, require_feature, require_right, Actor, Guild, Time},
    settings::{load, Feature, Right},
    shop::Item,
    store::{Read, Record, WriteTx},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};

const HOUR: Time = 3600;
const MAX_INGREDIENTS: usize = 10;
const MAX_HOURS: u32 = 365 * 24;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipe {
    pub id: u64,
    pub result: Stack,
    /// Items and currencies that are used up.
    pub ingredients: Vec<Stack>,
    /// Real time until the result is ready; 0 for at once.
    pub hours: u32,
    #[serde(default)]
    pub min_level: Option<u8>,
    pub active: bool,
    /// Counts the changes, see `craft`.
    #[serde(default)]
    pub revision: u32,
}

impl Record for Recipe {
    const KIND: &'static str = "recipe";
    fn id(&self) -> u64 {
        self.id
    }
}

/// Something being made. The ingredients are already used up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CraftingJob {
    pub id: u64,
    pub by: Party,
    /// Copies, so that changes of the recipe do not matter anymore.
    pub result: Stack,
    pub name: String,
    pub ready: Time,
}

impl Record for CraftingJob {
    const KIND: &'static str = "crafting-job";
    fn id(&self) -> u64 {
        self.id
    }
}

impl CraftingJob {
    fn finish(&self, tx: &mut WriteTx) -> Result<()> {
        give(tx, self.by, self.result, MoveReason::Crafting)?;
        tx.delete::<Self>(self.id)
    }
}

fn find(tx: &impl Read, id: u64) -> Result<Recipe> {
    tx.find(id)?.ok_or_else(|| {
        refusal(
            "Dieses Rezept gibt es nicht.",
            "This recipe does not exist.",
        )
    })
}

/// How much of the first ingredient is needed and there. Because crafting
/// uses it up, a repeated click with the same numbers is refused.
fn quote(tx: &impl Read, recipe: &Recipe, party: Party) -> Result<Quote> {
    let first = recipe
        .ingredients
        .first()
        .ok_or_else(|| refusal("Das Rezept ist leer.", "The recipe is empty."))?;
    let owner = party.owner(tx, first.good)?;
    Ok(Quote {
        pay: first.amount,
        receive: recipe.result.amount,
        balance: goods(tx, owner)?.count(first.good),
    })
}

/// Whether a character is making something.
pub(crate) fn binds(tx: &impl Read, character: u64) -> Result<bool> {
    let jobs: Vec<CraftingJob> = tx.all()?;
    Ok(jobs.iter().any(|job| job.by.character == Some(character)))
}

impl Guild {
    /// Recipes players can use, or all of them for moderators.
    pub fn recipes(&self, actor: &Actor, all: bool) -> Result<Vec<Recipe>> {
        self.db.read(|tx| {
            let all = all && actor.may(&load(tx)?, Right::ManageRecipes);
            let mut recipes: Vec<Recipe> = tx.all()?;
            recipes.retain(|r| all || r.active);
            Ok(recipes)
        })
    }

    pub fn recipe(&self, id: u64) -> Result<Recipe> {
        self.db.read(|tx| find(tx, id))
    }

    /// Create a recipe (ID 0) or change an existing one.
    pub fn save_recipe(&self, actor: &Actor, mut recipe: Recipe) -> Result<Recipe> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Crafting)?;
            require_right(actor, &settings, Right::ManageRecipes)?;
            require(
                matches!(recipe.result.good, Good::Item(_)),
                "Herstellen lassen sich nur Gegenstände.",
                "Only items can be crafted.",
            )?;
            // NOTE: Without an ingredient, `quote` could not detect repeated
            // clicks.
            require(
                (1..=MAX_INGREDIENTS).contains(&recipe.ingredients.len()),
                "Ein Rezept braucht 1 bis 10 Zutaten.",
                "A recipe needs 1 to 10 ingredients.",
            )?;
            require(
                recipe.hours <= MAX_HOURS,
                "Die Herstellung darf höchstens ein Jahr dauern.",
                "Crafting can take at most one year.",
            )?;
            for stack in recipe.ingredients.iter().chain([&recipe.result]) {
                stack.require_valid()?;
                good_scope(tx, stack.good)?;
            }
            if recipe.id == 0 {
                recipe.id = tx.next_id::<Recipe>()?;
            } else {
                recipe.revision = find(tx, recipe.id)?.revision + 1;
            }
            tx.save(&recipe)?;
            Ok(recipe)
        })
    }

    /// What `craft` will compare. Changes nothing.
    pub fn quote_crafting(&self, actor: &Actor, recipe: u64, character: u64) -> Result<Quote> {
        self.db.read(|tx| {
            let party = Party::checked(tx, actor, Some(character))?;
            quote(tx, &find(tx, recipe)?, party)
        })
    }

    /// Use up the ingredients and begin. Returns when the result is ready.
    ///
    /// NOTE: `confirmed` covers only the first ingredient. `revision` is the
    /// one of the recipe the player has seen, so the others are the same too.
    pub fn craft(
        &self,
        actor: &Actor,
        recipe: u64,
        revision: u32,
        character: u64,
        confirmed: Quote,
    ) -> Result<Time> {
        self.db.write(|tx| {
            let settings = load(tx)?;
            require_feature(&settings, Feature::Crafting)?;
            let recipe = find(tx, recipe)?;
            require(
                recipe.revision == revision,
                "Das Rezept hat sich inzwischen geändert. Bitte noch einmal ansehen.",
                "The recipe has changed meanwhile. Please look again.",
            )?;
            require(
                recipe.active,
                "Dieses Rezept ist ausgeschaltet.",
                "This recipe is switched off.",
            )?;
            let by = Party::checked(tx, actor, Some(character))?;
            let crafter = crate::characters::find(tx, character)?;
            require_min_level(recipe.min_level, Some(&crafter))?;
            require(
                !binds(tx, character)?,
                "Dieser Charakter stellt schon etwas her.",
                "This character is already crafting something.",
            )?;
            quote(tx, &recipe, by)?.require_same(confirmed)?;
            for ingredient in &recipe.ingredients {
                if let Good::Currency(id) = ingredient.good {
                    require_may_spend(actor, &settings, &find_currency(tx, id)?)?;
                }
                take(tx, by, *ingredient, MoveReason::Crafting)?;
            }
            let Good::Item(item) = recipe.result.good else {
                return Err(refusal(
                    "Das Rezept ist ungültig.",
                    "The recipe is invalid.",
                ));
            };
            let job = CraftingJob {
                id: tx.next_id::<CraftingJob>()?,
                by,
                result: recipe.result,
                name: Item::find(tx, item)?.text.name,
                ready: now() + Time::from(recipe.hours) * HOUR,
            };
            if recipe.hours == 0 {
                job.finish(tx)?;
            } else {
                tx.save(&job)?;
            }
            Ok(job.ready)
        })
    }

    /// What the person's characters are making.
    pub fn crafting_jobs(&self, actor: &Actor) -> Result<Vec<CraftingJob>> {
        let mut jobs: Vec<CraftingJob> = self.db.read(Read::all)?;
        jobs.retain(|job| job.by.user == actor.user);
        Ok(jobs)
    }

    /// Hand out finished items. Called regularly.
    pub(crate) fn finish_crafting(&self, now: Time) -> Result<()> {
        let is_due = |job: &CraftingJob| job.ready <= now;
        // Usually nothing is due, so avoid the slower write transaction.
        if !self.db.read(Read::all::<CraftingJob>)?.iter().any(is_due) {
            return Ok(());
        }
        self.db.write(|tx| {
            for job in tx.all::<CraftingJob>()?.into_iter().filter(is_due) {
                job.finish(tx)?;
                let (count, name) = (job.result.amount, &job.name);
                notify(
                    tx,
                    job.by.user,
                    &format!("Fertig hergestellt: {count} × **{name}**."),
                    &format!("Finished crafting: {count} × **{name}**."),
                )?;
            }
            Ok(())
        })
    }
}
