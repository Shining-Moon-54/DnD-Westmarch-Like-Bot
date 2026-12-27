//! Stories about currencies, exchange, shop and campaigns.
mod world;

use westmarch_core::{
    auctions::NewAuction,
    campaigns::{EntryKind, EntryText, Visibility},
    crafting::Recipe,
    economy::{Currency, ExchangeRule, Good, MoveReason, Owner, Quote, Scope, Stack},
    guild::{now, Actor},
    settings::{Feature, Reward},
    shop::{Item, ItemText, Offer},
};
use world::{actor, admin, dm, refused, sheet, World};

fn currency(name: &str, scope: Scope) -> Currency {
    Currency {
        id: 0,
        name: name.into(),
        symbol: name.into(),
        decimals: 0,
        scope,
        dm_only: false,
        tradable: true,
        player_reward: Reward::default(),
        dm_reward: Reward::default(),
        active: true,
    }
}

fn item(name: &str, scope: Scope) -> Item {
    Item {
        id: 0,
        text: ItemText {
            name: name.into(),
            ..ItemText::default()
        },
        scope,
        tradable: true,
    }
}

fn offer(good: Good, currency: u64, price: u64) -> Offer {
    Offer {
        id: 0,
        good,
        currency,
        price,
        stock: None,
        per_person: None,
        min_level: None,
        role: None,
        active: true,
    }
}

impl World {
    fn currency(&self, currency: Currency) -> u64 {
        self.guild.save_currency(&admin(), currency).unwrap().id
    }

    fn offer(&self, offer: Offer) -> u64 {
        self.guild.create_offer(&admin(), offer).unwrap().offer.id
    }

    fn give(&self, owner: Owner, good: Good, amount: i64) {
        self.guild
            .correct_goods(&admin(), owner, good, amount, "Start")
            .unwrap();
    }

    fn account_has(&self, user: u64, good: Good) -> u64 {
        self.guild.account(user).unwrap().goods.count(good)
    }

    fn character_has(&self, user: u64, character: u64, good: Good) -> u64 {
        let character = self.guild.own_character(&actor(user), character);
        character.unwrap().goods.count(good)
    }
}

#[test]
fn quests_pay_every_currency_to_the_right_owner() {
    let world = World::new(|_| {});
    let gold = world.currency(Currency {
        player_reward: Reward {
            per_quest: 10,
            per_hour: 5,
        },
        ..currency("Gold", Scope::Character)
    });
    let fame = world.currency(Currency {
        player_reward: Reward {
            per_quest: 1,
            per_hour: 0,
        },
        dm_reward: Reward {
            per_quest: 3,
            per_hour: 0,
        },
        ..currency("Ruhm", Scope::Account)
    });
    world.currency(Currency {
        active: false,
        player_reward: Reward {
            per_quest: 99,
            per_hour: 0,
        },
        ..currency("Alt", Scope::Account)
    });
    let (here, absent) = (world.character(5, 1).id, world.character(6, 1).id);
    let quest = world.open_quest(|_| {});
    for (user, character) in [(5, here), (6, absent)] {
        let applied = world.guild.apply(&actor(user), quest, character, "");
        applied.unwrap();
    }
    world.guild.select_players(&dm(), quest, &[5, 6]).unwrap();
    world.guild.start_quest(&dm(), quest).unwrap();
    let done = world.guild.complete_quest(&dm(), quest, 120, &[5]).unwrap();
    refused(world.guild.complete_quest(&dm(), quest, 120, &[5]));

    assert_eq!(done.result.unwrap().currencies.len(), 2);
    assert_eq!(world.character_has(5, here, Good::Currency(gold)), 20);
    assert_eq!(world.account_has(5, Good::Currency(fame)), 1);
    assert_eq!(world.account_has(2, Good::Currency(fame)), 3);
    assert_eq!(world.character_has(6, absent, Good::Currency(gold)), 0);
    // XP and currencies are saved in the same records and must not overwrite
    // each other.
    assert_eq!(world.guild.own_character(&actor(5), here).unwrap().xp, 9);
    assert_eq!(world.guild.account(2).unwrap().dm_xp, 7);
}

#[test]
fn currencies_are_defined_by_administrators_only() {
    let world = World::new(|_| {});
    let gold = currency("Gold", Scope::Character);
    refused(world.guild.save_currency(&dm(), gold.clone()));
    // The balance of a DM belongs to the account.
    refused(world.guild.save_currency(
        &admin(),
        Currency {
            dm_reward: Reward {
                per_quest: 1,
                per_hour: 0,
            },
            ..gold.clone()
        },
    ));
    let id = world.currency(gold.clone());
    refused(world.guild.save_currency(
        &admin(),
        Currency {
            id,
            decimals: 2,
            ..gold
        },
    ));
}

#[test]
fn exchange_follows_rate_level_and_fee_exactly_once() {
    let world = World::new(|_| {});
    let fame = world.currency(currency("Ruhm", Scope::Account));
    let gold = world.currency(currency("Gold", Scope::Character));
    let hero = world.character(5, 4).id;
    world.give(Owner::Account(5), Good::Currency(fame), 10);
    let rule = ExchangeRule {
        id: 0,
        from: fame,
        to: gold,
        give: 2,
        get: 10,
        get_per_level: 5,
        fee: 1,
        min_level: Some(3),
        active: true,
    };
    refused(world.guild.save_exchange_rule(&dm(), rule.clone()));
    let rule = world.guild.save_exchange_rule(&admin(), rule).unwrap().rule;

    let (guild, player) = (&world.guild, actor(5));
    refused(guild.quote_exchange(&player, rule.id, None, 1));
    // Characters of others cannot be used.
    refused(guild.quote_exchange(&actor(6), rule.id, Some(hero), 1));
    let quote = guild.quote_exchange(&player, rule.id, Some(hero), 2);
    let quote = quote.unwrap();
    let expected = Quote {
        pay: 5,
        receive: 60,
        balance: 10,
    };
    assert_eq!(quote, expected);
    let exchange = || guild.exchange(&player, rule.id, Some(hero), 2, quote);
    exchange().unwrap();
    refused(exchange());
    assert_eq!(world.account_has(5, Good::Currency(fame)), 5);
    assert_eq!(world.character_has(5, hero, Good::Currency(gold)), 60);
    // Affordable once more, but not twice.
    let quote = guild.quote_exchange(&player, rule.id, Some(hero), 3);
    refused(guild.exchange(&player, rule.id, Some(hero), 3, quote.unwrap()));
    // There is no way back without a rule for it.
    assert_eq!(guild.exchanges(&player, false).unwrap().len(), 1);

    // A changed rate invalidates what the player has seen.
    let quote = guild.quote_exchange(&player, rule.id, Some(hero), 1);
    let worse = ExchangeRule {
        get: 1,
        ..rule.clone()
    };
    guild.save_exchange_rule(&admin(), worse).unwrap();
    refused(guild.exchange(&player, rule.id, Some(hero), 1, quote.unwrap()));

    let history = guild.movements(&player, 5, 10).unwrap();
    assert_eq!(history.len(), 3);
    assert_eq!(history[0].reason, MoveReason::Exchange);
    refused(guild.movements(&actor(6), 5, 10));
}

#[test]
fn dm_currency_needs_the_role_but_survives_losing_it() {
    let world = World::new(|_| {});
    let token = world.currency(Currency {
        dm_only: true,
        tradable: false,
        ..currency("DM", Scope::Account)
    });
    let slot = world.offer(offer(Good::Slot, token, 5));
    world.configure(|s| s.character_slots = Some(1));
    world.give(Owner::Account(2), Good::Currency(token), 10);
    let guild = &world.guild;

    let former = actor(2);
    assert!(guild.offers(&former, false).unwrap().is_empty());
    refused(guild.quote_purchase(&former, slot, None, 1));
    assert_eq!(world.account_has(2, Good::Currency(token)), 10);

    // One more character for five tokens.
    guild.create_character(&dm(), sheet(1)).unwrap();
    refused(guild.create_character(&dm(), sheet(1)));
    let quote = guild.quote_purchase(&dm(), slot, None, 1).unwrap();
    guild.buy(&dm(), slot, None, 1, quote).unwrap();
    guild.create_character(&dm(), sheet(1)).unwrap();
    refused(guild.create_character(&dm(), sheet(1)));
    // More than 25 places would be useless.
    refused(guild.quote_purchase(&dm(), slot, None, 24));
}

#[test]
fn purchases_respect_stock_limits_and_balance() {
    let world = World::new(|_| {});
    let gold = world.currency(currency("Gold", Scope::Account));
    let guild = &world.guild;
    refused(guild.save_item(&dm(), item("Heiltrank", Scope::Character)));
    let potion = guild.save_item(&admin(), item("Heiltrank", Scope::Character));
    let potion = Good::Item(potion.unwrap().id);
    refused(guild.create_offer(&admin(), offer(potion, gold, 0)));
    let id = world.offer(Offer {
        stock: Some(3),
        per_person: Some(2),
        min_level: Some(2),
        ..offer(potion, gold, 10)
    });
    let (hero, novice, other) = (
        world.character(5, 2).id,
        world.character(5, 1).id,
        world.character(6, 2).id,
    );
    for user in [5, 6] {
        world.give(Owner::Account(user), Good::Currency(gold), 25);
    }
    let (five, six) = (actor(5), actor(6));
    refused(guild.quote_purchase(&five, id, Some(novice), 1));
    refused(guild.quote_purchase(&five, id, Some(hero), 3));
    let quote = guild.quote_purchase(&five, id, Some(hero), 2).unwrap();
    // Both see stock for two; only the first one gets them.
    let late = guild.quote_purchase(&six, id, Some(other), 2).unwrap();
    guild.buy(&five, id, Some(hero), 2, quote).unwrap();
    refused(guild.buy(&five, id, Some(hero), 2, quote));
    refused(guild.buy(&six, id, Some(other), 2, late));
    assert_eq!(world.account_has(6, Good::Currency(gold)), 25);
    assert_eq!(world.account_has(5, Good::Currency(gold)), 5);
    assert_eq!(world.character_has(5, hero, potion), 2);

    let Good::Item(potion_id) = potion else {
        unreachable!()
    };
    refused(guild.use_item(&six, hero, potion_id, 1));
    refused(guild.use_item(&five, hero, potion_id, 3));
    guild.use_item(&five, hero, potion_id, 2).unwrap();
    assert!(!guild
        .own_character(&five, hero)
        .unwrap()
        .goods
        .items
        .contains_key(&potion_id));
}

#[test]
fn editing_an_offer_keeps_purchases_made_meanwhile() {
    let world = World::new(|_| {});
    let gold = world.currency(currency("Gold", Scope::Account));
    let guild = &world.guild;
    let rope = guild.save_item(&admin(), item("Seil", Scope::Account));
    let rope = Good::Item(rope.unwrap().id);
    let id = world.offer(Offer {
        stock: Some(3),
        ..offer(rope, gold, 1)
    });
    world.give(Owner::Account(5), Good::Currency(gold), 10);
    // The form shows a stock of 3, then two are sold.
    let seen = guild.offer(&admin(), id).unwrap().offer.stock;
    let quote = guild.quote_purchase(&actor(5), id, None, 2).unwrap();
    guild.buy(&actor(5), id, None, 2, quote).unwrap();

    let save = |who: &Actor, seen, wanted, price| {
        guild.change_offer(who, id, |offer| {
            offer.price = price;
            offer.set_stock(seen, wanted)
        })
    };
    refused(save(&actor(5), seen, seen, 2));
    refused(save(&admin(), seen, seen, 0));
    let saved = save(&admin(), seen, seen, 2).unwrap().offer;
    assert_eq!((saved.price, saved.stock), (2, Some(1)));
    // A new number was based on the old one, so nothing at all is changed.
    refused(save(&admin(), seen, Some(10), 5));
    refused(save(&admin(), seen, None, 5));
    let kept = guild.offer(&admin(), id).unwrap().offer;
    assert_eq!((kept.price, kept.stock), (2, Some(1)));
    let filled = save(&admin(), Some(1), Some(10), 2).unwrap().offer;
    assert_eq!(filled.stock, Some(10));
}

#[test]
fn simultaneous_clicks_buy_once() {
    let world = World::new(|_| {});
    let gold = world.currency(currency("Gold", Scope::Account));
    let ship = world
        .guild
        .save_item(&admin(), item("Schiff", Scope::Account));
    let ship = Good::Item(ship.unwrap().id);
    let id = world.offer(offer(ship, gold, 10));
    world.give(Owner::Account(5), Good::Currency(gold), 100);
    let quote = world.guild.quote_purchase(&actor(5), id, None, 1).unwrap();
    let bought = std::thread::scope(|scope| {
        let buy = || world.guild.buy(&actor(5), id, None, 1, quote).is_ok();
        let clicks: Vec<_> = (0..8).map(|_| scope.spawn(buy)).collect();
        let results = clicks.into_iter().map(|c| c.join().unwrap());
        results.filter(|bought| *bought).count()
    });
    assert_eq!(bought, 1);
    assert_eq!(world.account_has(5, ship), 1);
    assert_eq!(world.account_has(5, Good::Currency(gold)), 90);
}

#[test]
fn imports_add_only_new_items() {
    let world = World::new(|_| {});
    let list = "Seil | Ausrüstung | | SRD 5.2 | 15 m\n\nFackel";
    let import = || world.guild.import_items(&admin(), list, Scope::Character);
    assert_eq!(import().unwrap().added, 2);
    let again = import().unwrap();
    assert_eq!((again.added, again.skipped.len()), (0, 2));
    let items = world.guild.items().unwrap();
    assert_eq!(items[1].text.source, "SRD 5.2");
    // One bad line, and nothing is saved.
    let bad = world
        .guild
        .import_items(&admin(), "Leiter\n | ohne Name", Scope::Character);
    refused(bad);
    assert_eq!(world.guild.items().unwrap().len(), 2);
}

#[test]
fn economy_can_be_switched_off_without_losing_anything() {
    let world = World::new(|_| {});
    let gold = world.currency(currency("Gold", Scope::Account));
    world.give(Owner::Account(5), Good::Currency(gold), 7);
    world.configure(|s| {
        for feature in [Feature::Trade, Feature::Auctions, Feature::Crafting] {
            s.features.remove(&feature);
        }
        s.features.remove(&Feature::Shop);
        s.features.remove(&Feature::Economy);
    });
    let more = world
        .guild
        .correct_goods(&admin(), Owner::Account(5), Good::Currency(gold), 1, "x");
    refused(more);
    assert_eq!(world.account_has(5, Good::Currency(gold)), 7);
}

fn entry(title: &str) -> EntryText {
    EntryText {
        title: title.into(),
        body: "Text".into(),
    }
}

#[test]
fn campaigns_protect_their_notes() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    refused(guild.save_campaign(&actor(5), None, "Krieg", "Im Norden"));
    let campaign = guild.save_campaign(&dm(), None, "Krieg", "Im Norden");
    let campaign = campaign.unwrap().id;
    for visibility in [
        Visibility::Public,
        Visibility::Members,
        Visibility::Dms,
        Visibility::Private,
    ] {
        guild
            .add_campaign_entry(&dm(), campaign, EntryKind::Event, visibility, &entry("X"))
            .unwrap();
    }
    let visible = |actor: &_| guild.campaign_entries(actor, campaign).unwrap().len();
    assert_eq!(visible(&actor(5)), 1);
    assert_eq!(visible(&admin()), 3);
    assert_eq!(visible(&dm()), 4);
    refused(guild.campaign_entry(&actor(5), 2));
    refused(guild.campaign_entry(&admin(), 4));

    // Taking part in a quest opens the entries for participants.
    let hero = world.character(5, 1).id;
    let quest = world.open_quest(|_| {});
    guild
        .set_quest_campaign(&dm(), quest, Some(campaign))
        .unwrap();
    guild.apply(&actor(5), quest, hero, "").unwrap();
    guild.select_players(&dm(), quest, &[5]).unwrap();
    assert_eq!(visible(&actor(5)), 1);
    guild
        .save_campaign(&dm(), Some(campaign), "Winterkrieg", "Im Norden")
        .unwrap();
    let title = guild.quest(&dm(), quest).unwrap().campaign.unwrap().title;
    assert_eq!(title, "Winterkrieg");
    guild.start_quest(&dm(), quest).unwrap();
    guild.complete_quest(&dm(), quest, 60, &[5]).unwrap();
    assert_eq!(visible(&actor(5)), 2);
    assert_eq!(guild.campaign(campaign).unwrap().quests, [quest]);
}

#[test]
fn two_dms_do_not_overwrite_each_other() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let campaign = guild.save_campaign(&dm(), None, "Krieg", "Im Norden");
    let campaign = campaign.unwrap().id;
    let public = Visibility::Public;
    guild
        .add_campaign_entry(&dm(), campaign, EntryKind::World, public, &entry("Friede"))
        .unwrap();
    let change =
        |actor: &_, seen, title| guild.change_campaign_entry(actor, 1, seen, public, &entry(title));
    change(&dm(), 1, "Krieg").unwrap();
    refused(change(&admin(), 1, "Waffenruhe"));
    let changed = change(&admin(), 2, "Waffenruhe").unwrap();
    assert_eq!(changed.versions.len(), 3);
    // Nobody can hide the entry of another DM for themselves.
    let hidden = guild.change_campaign_entry(&admin(), 1, 3, Visibility::Private, &entry("X"));
    refused(hidden);

    guild.end_campaign(&dm(), campaign, true).unwrap();
    refused(change(&dm(), 3, "Zu spät"));
}

fn stack(good: Good, amount: u64) -> Stack {
    Stack { good, amount }
}

/// Two players with a character each, a currency and an item.
struct Market {
    world: World,
    gold: Good,
    sword: Good,
    hero: u64,
    other: u64,
}

impl Market {
    /// User 5 has three swords, user 6 has 100 gold.
    fn new() -> Self {
        let world = World::new(|_| {});
        let gold = Good::Currency(world.currency(currency("Gold", Scope::Account)));
        let sword = world
            .guild
            .save_item(&admin(), item("Schwert", Scope::Character));
        let sword = Good::Item(sword.unwrap().id);
        let (hero, other) = (world.character(5, 1).id, world.character(6, 1).id);
        world.give(Owner::Character(hero), sword, 3);
        world.give(Owner::Account(6), gold, 100);
        Self {
            world,
            gold,
            sword,
            hero,
            other,
        }
    }

    /// Swords and gold of users 5 and 6.
    fn goods(&self) -> [(u64, u64); 2] {
        [(5, self.hero), (6, self.other)].map(|(user, character)| {
            let swords = self.world.character_has(user, character, self.sword);
            (swords, self.world.account_has(user, self.gold))
        })
    }

    fn auction(&self, buyout: Option<u64>) -> u64 {
        let Good::Currency(currency) = self.gold else {
            unreachable!()
        };
        let new = NewAuction {
            goods: stack(self.sword, 2),
            currency,
            start_price: 10,
            buyout,
            hours: 24,
        };
        let hero = Some(self.hero);
        let auction = self.world.guild.start_auction(&actor(5), hero, new);
        auction.unwrap().id
    }
}

#[test]
fn trades_reserve_goods_and_happen_once() {
    let market = Market::new();
    let (guild, gold, sword) = (&market.world.guild, market.gold, market.sword);
    market.world.configure(|s| s.trade_fee_percent = 10);
    let (hero, other) = (Some(market.hero), Some(market.other));
    let offer = |count, price| {
        let price = Some(stack(gold, price));
        guild.offer_trade(&actor(5), hero, 6, stack(sword, count), price)
    };
    let id = offer(2, 55).unwrap().id;
    assert_eq!(market.goods(), [(1, 0), (0, 100)]);
    refused(offer(2, 1));
    // Only the person the offer is for can see and accept it.
    refused(guild.trade(&actor(7), id));
    refused(guild.accept_trade(&actor(7), id, None));
    refused(guild.accept_trade(&actor(5), id, hero));
    refused(guild.end_trade(&actor(7), id));
    // The sword needs a character.
    refused(guild.accept_trade(&actor(6), id, None));
    guild.accept_trade(&actor(6), id, other).unwrap();
    refused(guild.accept_trade(&actor(6), id, other));
    // 10 % of 55 are 5, rounded down.
    assert_eq!(market.goods(), [(1, 50), (2, 45)]);

    // Too expensive, declined, or without an answer: everything returns.
    let id = offer(1, 46).unwrap().id;
    refused(guild.accept_trade(&actor(6), id, other));
    guild.end_trade(&actor(6), id).unwrap();
    offer(1, 1).unwrap();
    guild.process_due(now() + 6 * 24 * 3600).unwrap();
    assert_eq!(market.goods()[0].0, 0);
    guild.process_due(now() + 8 * 24 * 3600).unwrap();
    guild.process_due(now() + 8 * 24 * 3600).unwrap();
    assert_eq!(market.goods(), [(1, 50), (2, 45)]);
}

#[test]
fn own_account_and_untradable_goods_are_blocked() {
    let market = Market::new();
    let (guild, sword) = (&market.world.guild, market.sword);
    let second = market.world.character(5, 1).id;
    let hero = Some(market.hero);
    let to_self = || guild.offer_trade(&actor(5), hero, 5, stack(sword, 1), None);
    refused(to_self());
    // Trading and the auction house have separate settings.
    let id = market.auction(None);
    market.world.configure(|s| s.trade_own_account = true);
    let gift = to_self().unwrap().id;
    guild.accept_trade(&actor(5), gift, Some(second)).unwrap();
    assert_eq!(market.world.character_has(5, second, sword), 1);
    refused(guild.bid(&actor(5), id, Some(second), 10));

    let bound = Item {
        tradable: false,
        ..item("Seelenring", Scope::Character)
    };
    let bound = Good::Item(guild.save_item(&admin(), bound).unwrap().id);
    market.world.give(Owner::Character(market.hero), bound, 1);
    refused(guild.offer_trade(&actor(5), hero, 6, stack(bound, 1), None));
}

#[test]
fn auctions_pay_and_deliver_once() {
    let market = Market::new();
    let guild = &market.world.guild;
    market.world.configure(|s| {
        s.auction_fee_percent = 10;
        s.auction_step_percent = 10;
    });
    let third = market.world.character(7, 1).id;
    market.world.give(Owner::Account(7), market.gold, 100);
    let id = market.auction(None);
    assert_eq!(market.goods()[0].0, 1);
    let bid = |user, character, amount| guild.bid(&actor(user), id, Some(character), amount);
    refused(bid(5, market.hero, 10));
    refused(bid(6, market.other, 9));
    bid(6, market.other, 50).unwrap();
    // At least 10 % more.
    refused(bid(7, third, 54));
    bid(7, third, 55).unwrap();
    assert_eq!(market.world.account_has(6, market.gold), 100);
    // Raising the own bid needs only the difference.
    bid(7, third, 100).unwrap();
    refused(guild.cancel_auction(&actor(5), id));
    guild.process_due(now() + 23 * 3600).unwrap();
    assert_eq!(guild.auctions().unwrap().len(), 1);
    guild.process_due(now() + 25 * 3600).unwrap();
    guild.process_due(now() + 25 * 3600).unwrap();
    assert_eq!(market.goods(), [(1, 90), (0, 100)]);
    assert_eq!(market.world.character_has(7, third, market.sword), 2);
    assert_eq!(market.world.account_has(7, market.gold), 0);
}

#[test]
fn simultaneous_buyouts_sell_once() {
    let market = Market::new();
    let third = market.world.character(7, 1).id;
    market.world.give(Owner::Account(7), market.gold, 100);
    let id = market.auction(Some(40));
    let guild = &market.world.guild;
    let bought = std::thread::scope(|scope| {
        let buyers = [(6, market.other), (7, third)];
        let buyers = buyers.into_iter().cycle().take(8);
        let clicks: Vec<_> = buyers
            .map(|(user, character)| {
                // More than the price, but only the price is paid.
                scope.spawn(move || guild.bid(&actor(user), id, Some(character), 60).is_ok())
            })
            .collect();
        let results = clicks.into_iter().map(|c| c.join().unwrap());
        results.filter(|bought| *bought).count()
    });
    assert_eq!(bought, 1);
    let gold = [5, 6, 7].map(|user| market.world.account_has(user, market.gold));
    assert_eq!(gold.iter().sum::<u64>(), 200);
    assert_eq!(gold[0], 40);
}

#[test]
fn switching_off_returns_everything() {
    let market = Market::new();
    let before = market.goods();
    let guild = &market.world.guild;
    let id = market.auction(None);
    guild.bid(&actor(6), id, Some(market.other), 30).unwrap();
    let hero = Some(market.hero);
    guild
        .offer_trade(&actor(5), hero, 6, stack(market.sword, 1), None)
        .unwrap();
    assert_eq!(market.goods(), [(0, 0), (0, 70)]);
    market.world.configure(|s| {
        s.features.remove(&Feature::Trade);
        s.features.remove(&Feature::Auctions);
    });
    assert_eq!(market.goods(), before);
    // The people concerned are told.
    assert!(market
        .world
        .messages(6)
        .iter()
        .any(|m| m.contains("abgebrochen")));
}

#[test]
fn crafting_uses_ingredients_once_and_takes_time() {
    let market = Market::new();
    let guild = &market.world.guild;
    let blade = guild.save_item(&admin(), item("Flammenschwert", Scope::Character));
    let blade = Good::Item(blade.unwrap().id);
    let recipe = Recipe {
        id: 0,
        result: stack(blade, 1),
        ingredients: vec![stack(market.sword, 1), stack(market.gold, 20)],
        hours: 48,
        min_level: None,
        active: true,
        revision: 0,
    };
    refused(guild.save_recipe(&actor(5), recipe.clone()));
    refused(guild.save_recipe(
        &admin(),
        Recipe {
            ingredients: vec![],
            ..recipe.clone()
        },
    ));
    let id = guild.save_recipe(&admin(), recipe.clone()).unwrap().id;
    let (player, hero) = (actor(5), market.hero);
    let quote = || guild.quote_crafting(&player, id, hero).unwrap();
    // Without gold nothing is used up, not even the sword.
    refused(guild.craft(&player, id, 0, hero, quote()));
    assert_eq!(market.goods()[0], (3, 0));
    market.world.give(Owner::Account(5), market.gold, 50);
    guild.craft(&player, id, 0, hero, quote()).unwrap();
    refused(guild.craft(&player, id, 0, hero, quote()));
    assert_eq!(market.goods()[0], (2, 30));
    guild.process_due(now() + 47 * 3600).unwrap();
    assert_eq!(market.world.character_has(5, hero, blade), 0);
    guild.process_due(now() + 49 * 3600).unwrap();
    guild.process_due(now() + 49 * 3600).unwrap();
    assert_eq!(market.world.character_has(5, hero, blade), 1);

    // Without waiting time, the second click is recognized by the numbers.
    let instant = Recipe {
        id,
        hours: 0,
        ingredients: vec![stack(market.sword, 1)],
        ..recipe
    };
    guild.save_recipe(&admin(), instant).unwrap();
    let confirmed = quote();
    // The recipe on the open page is an older one.
    refused(guild.craft(&player, id, 0, hero, confirmed));
    guild.craft(&player, id, 1, hero, confirmed).unwrap();
    refused(guild.craft(&player, id, 1, hero, confirmed));
    assert_eq!(market.world.character_has(5, hero, blade), 2);
}

#[test]
fn only_dms_craft_with_their_currency() {
    let market = Market::new();
    let (guild, hero) = (&market.world.guild, market.hero);
    let seal = Good::Currency(market.world.currency(Currency {
        dm_only: true,
        tradable: false,
        ..currency("Siegel", Scope::Account)
    }));
    market.world.give(Owner::Account(5), seal, 1);
    let recipe = Recipe {
        id: 0,
        result: stack(market.sword, 1),
        ingredients: vec![stack(seal, 1)],
        hours: 0,
        min_level: None,
        active: true,
        revision: 0,
    };
    let id = guild.save_recipe(&admin(), recipe).unwrap().id;
    let craft = |who: &Actor| {
        let quote = guild.quote_crafting(who, id, hero).unwrap();
        guild.craft(who, id, 0, hero, quote)
    };
    refused(craft(&actor(5)));
    craft(&Actor {
        roles: vec![20],
        ..actor(5)
    })
    .unwrap();
}

/// Otherwise goods would arrive at a character nobody can use anymore.
#[test]
fn characters_with_open_business_cannot_retire() {
    let market = Market::new();
    let guild = &market.world.guild;
    let retire = |user, character| guild.retire_character(&actor(user), character);

    // Seller and highest bidder are bound, whoever was outbid is free.
    let auction = market.auction(None);
    refused(retire(5, market.hero));
    guild
        .bid(&actor(6), auction, Some(market.other), 10)
        .unwrap();
    refused(retire(6, market.other));
    let third = market.world.character(7, 1).id;
    market.world.give(Owner::Account(7), market.gold, 100);
    guild.bid(&actor(7), auction, Some(third), 20).unwrap();
    retire(6, market.other).unwrap();
    refused(retire(7, third));
    guild.process_due(now() + 25 * 3600).unwrap();
    retire(7, third).unwrap();

    let hero = Some(market.hero);
    let gift = guild.offer_trade(&actor(5), hero, 6, stack(market.sword, 1), None);
    refused(retire(5, market.hero));
    guild.end_trade(&actor(5), gift.unwrap().id).unwrap();

    let blade = guild.save_item(&admin(), item("Klinge", Scope::Character));
    let recipe = Recipe {
        id: 0,
        result: stack(Good::Item(blade.unwrap().id), 1),
        ingredients: vec![stack(market.sword, 1)],
        hours: 1,
        min_level: None,
        active: true,
        revision: 0,
    };
    let id = guild.save_recipe(&admin(), recipe).unwrap().id;
    let quote = guild.quote_crafting(&actor(5), id, market.hero).unwrap();
    guild.craft(&actor(5), id, 0, market.hero, quote).unwrap();
    refused(retire(5, market.hero));
    guild.process_due(now() + 2 * 3600).unwrap();
    retire(5, market.hero).unwrap();
}

#[test]
fn nobody_fills_the_offers_of_another_person() {
    let market = Market::new();
    let guild = &market.world.guild;
    let offer = |to| guild.offer_trade(&actor(6), None, to, stack(market.gold, 1), None);
    for _ in 0..5 {
        offer(5).unwrap();
    }
    refused(offer(5));
    offer(7).unwrap();
}

#[test]
fn goods_have_different_names() {
    let market = Market::new();
    let guild = &market.world.guild;
    refused(guild.save_item(&admin(), item("schwert", Scope::Account)));
    refused(guild.save_item(&admin(), item("Gold", Scope::Account)));
    refused(guild.save_currency(&admin(), currency("Schwert", Scope::Account)));
    let imported = guild.import_items(&admin(), "Gold\nSeil", Scope::Account);
    assert_eq!(imported.unwrap().skipped, ["Gold"]);
    // Other changes and a different spelling of the own name stay possible.
    let Good::Item(id) = market.sword else {
        unreachable!()
    };
    let mut sword = guild.item(id).unwrap();
    sword.text.name = "SCHWERT".into();
    guild.save_item(&admin(), sword.clone()).unwrap();
    sword.text.name = "Seil".into();
    refused(guild.save_item(&admin(), sword));
}
