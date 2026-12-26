//! Stories about currencies, exchange, shop and campaigns.
mod world;

use westmarch_core::{
    campaigns::{EntryKind, EntryText, Visibility},
    economy::{Currency, ExchangeRule, Good, MoveReason, Owner, Quote, Scope},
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
        self.guild.save_offer(&admin(), offer).unwrap().offer.id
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
    refused(guild.save_offer(&admin(), offer(potion, gold, 0)));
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
