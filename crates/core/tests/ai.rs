//! Who may ask the AI, what it gets to read, and what orders can do.
mod world;

use westmarch_core::{
    ai::{read_plan, Command},
    campaigns::{EntryKind, EntryText, Visibility},
    guild::now,
    quests::QuestStatus,
    rules::RuleText,
    settings::Feature,
};
use world::*;

const DAY: i64 = 24 * HOUR;

#[test]
fn questions_contain_only_what_the_person_may_read() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let rule = |title: &str| RuleText {
        category: "Reisen".into(),
        title: title.into(),
        body: "Fliegen ist verboten.".into(),
    };
    let published = guild
        .draft_rule(&admin(), None, &rule("Reittiere"))
        .unwrap();
    guild.publish_rule(&admin(), published.id).unwrap();
    guild
        .draft_rule(&admin(), None, &rule("Geheimer Entwurf"))
        .unwrap();
    let mut info = info();
    info.title = "Offene Höhle".into();
    info.hidden_warnings = "Verborgene Warnung".into();
    let open = guild.create_quest(&dm(), info.clone()).unwrap();
    guild.publish_quest(&dm(), open.id).unwrap();
    info.title = "Unfertige Quest".into();
    guild.create_quest(&dm(), info).unwrap();
    let campaign = guild.save_campaign(&dm(), None, "Norden", "Kalt").unwrap();
    for (title, visibility) in [
        ("Öffentliche Chronik", Visibility::Public),
        ("Notiz der DMs", Visibility::Dms),
        ("Eigenes Tagebuch", Visibility::Private),
    ] {
        let text = EntryText {
            title: title.into(),
            body: "Text".into(),
        };
        guild
            .add_campaign_entry(&dm(), campaign.id, EntryKind::Event, visibility, &text)
            .unwrap();
    }
    world.character(5, 3);

    // Not even the DM sends more than the public texts to the provider.
    for person in [actor(5), dm(), admin()] {
        let prompt = guild.ask_ai(&person, "Darf ich fliegen?", now()).unwrap();
        for part in ["Reittiere", "Offene Höhle", "Öffentliche Chronik"] {
            assert!(prompt.text.contains(part), "{part}");
        }
        for part in [
            "Geheimer Entwurf",
            "Verborgene Warnung",
            "Unfertige Quest",
            "Notiz der DMs",
            "Eigenes Tagebuch",
        ] {
            assert!(!prompt.text.contains(part), "{part}");
        }
        assert_eq!(prompt.text.contains("own_character"), person.user == 5);
    }
}

#[test]
fn use_is_limited_per_day() {
    let world = World::new(|s| {
        s.ai.per_person = 2;
        s.ai.per_day = 3;
    });
    let ask = |user, time| world.guild.ask_ai(&actor(user), "Hallo?", time);
    ask(5, 0).unwrap();
    ask(5, 1).unwrap();
    assert!(refused(ask(5, 2)).contains("Du hast"));
    ask(6, 3).unwrap();
    assert!(refused(ask(6, 4)).contains("Die KI wurde"));
    ask(5, DAY).unwrap();

    world.configure(|s| {
        s.features.remove(&Feature::Ai);
    });
    assert!(refused(ask(7, 2 * DAY)).contains("ausgeschaltet"));
}

#[test]
fn only_administrators_give_orders() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let order = "Lege die Regel Reittiere an";
    for person in [actor(5), dm()] {
        assert!(refused(guild.order_ai(&person, order, now())).contains("nur Administratoren"));
    }
    assert!(guild
        .order_ai(&admin(), order, now())
        .unwrap()
        .text
        .contains(order));

    let answer = r#"{"commands": [
        {"do": "draft_rule", "category": "Reisen", "title": "Reittiere", "body": "Kein Fliegen."},
        {"do": "draft_quest", "title": "Höhle", "description": "Tief", "start": "31.01.2030 19:30",
         "hours": 3.5, "min_players": 2, "max_players": 4},
        {"do": "add_items", "items": [{"name": "Seil | lang"}]},
        {"do": "offer_item", "item": "seil | lang", "currency": "Gold", "price": "1"},
        {"do": "switch_feature", "feature": "maps", "on": false},
        {"do": "switch_feature", "feature": "quests", "on": false}
    ]}"#;
    let commands = read_plan(answer, order).unwrap().commands;
    // The confirmation is checked again, whoever has got hold of the plan.
    for command in &commands {
        assert!(guild.carry_out(&dm(), command).is_err());
    }
    let results: Vec<_> = commands
        .iter()
        .map(|c| guild.carry_out(&admin(), c))
        .collect();
    // There is no currency called "Gold", and quests are always on.
    let worked: Vec<_> = results.iter().map(Result::is_ok).collect();
    assert_eq!(worked, [true, true, true, false, true, false]);

    let rules = guild.all_rules(&admin()).unwrap();
    assert!(rules[0].published().is_none() && rules[0].draft.is_some());
    let quests = guild.quests(&admin()).unwrap();
    assert_eq!(
        (quests[0].status, quests[0].info.minutes),
        (QuestStatus::Draft, 210)
    );
    assert_eq!(guild.items().unwrap()[0].text.name, "Seil | lang");
    assert!(!guild.settings().has(Feature::Maps));
    let module = Command::InstallModule {
        url: String::new(),
        sha256: String::new(),
    };
    assert!(guild.carry_out(&admin(), &module).is_err());
}
