//! Complete stories through the public use cases, like a frontend uses them.
mod world;

use westmarch_core::{
    beyond::{Entry, EntryKind},
    characters::{Character, CharacterStatus, Decision, LevelCheck, Review, Sheet},
    guild::{now, Account, Actor, Guild},
    quests::{Quest, QuestStatus},
    rules::RuleText,
    settings::{Difficulty, Feature},
};
use world::{actor, admin, dm, info, refused, sheet, World, HOUR};

#[test]
fn a_new_version_is_announced_once() {
    let world = World::new(|_| {});
    let announce = |version| {
        let guild = &world.guild;
        guild.announce_version(version, "https://x").unwrap();
        guild.pending_tasks().unwrap().len()
    };
    assert_eq!(announce("1.0.0"), 0);
    world.configure(|s| s.moderator_channel = Some(88));
    assert_eq!(announce("1.0.0"), 1);
    assert_eq!(announce("1.0.0"), 1);
    assert_eq!(announce("1.1.0"), 2);
}

#[test]
fn optional_features_are_off_until_an_administrator_changes_it() {
    let dir = tempfile::tempdir().unwrap();
    let guild = Guild::open(&dir.path().join("test.redb")).unwrap();
    // Decision of the owner: these three are always there.
    guild.create_character(&actor(5), sheet(1)).unwrap();
    guild.create_quest(&admin(), info()).unwrap();
    assert!(guild.settings().has(Feature::Rules));

    for feature in Feature::OPTIONAL {
        assert!(!guild.settings().has(feature));
    }
    refused(guild.configure(&actor(5), |_| Ok(())));
    // The shop needs currencies.
    refused(guild.configure(&admin(), |s| {
        s.features.insert(Feature::Shop);
        Ok(())
    }));
    assert!(guild.settings().features.is_empty());
}

#[test]
fn only_moderators_decide_and_only_once() {
    let world = World::new(|s| s.moderator_role = Some(30));
    let guild = &world.guild;
    let moderator = Actor {
        roles: vec![30],
        ..actor(3)
    };
    let id = guild.create_character(&actor(5), sheet(3)).unwrap().id;
    let review_revision = |who: &Actor, revision, decision, note| {
        guild.review_character(who, id, revision, decision, note)
    };
    let review = |who: &Actor, decision, note| review_revision(who, 0, decision, note);
    refused(review(&actor(5), Decision::Approve, ""));
    refused(guild.review_queue(&dm()));
    // Requests for changes need a reason.
    refused(review(&moderator, Decision::RequestChanges, " "));
    review(&moderator, Decision::RequestChanges, "Zauber fehlen").unwrap();
    assert!(world.messages(5)[0].contains("Zauber fehlen"));

    // Others can neither see nor change it.
    refused(guild.own_character(&actor(6), id));
    refused(guild.edit_character(&actor(6), id, sheet(4)));
    guild.edit_character(&actor(5), id, sheet(4)).unwrap();
    assert_eq!(guild.review_queue(&moderator).unwrap().len(), 1);
    // The report of the first version is still open: the moderator is told
    // what is different and can approve it anyway.
    let Review::Changed { seen, now } = review(&moderator, Decision::Approve, "").unwrap() else {
        panic!("the change was not noticed");
    };
    assert_eq!((seen.unwrap().level, now.level), (3, 4));
    assert_eq!(guild.review_queue(&moderator).unwrap().len(), 1);
    let revision = now.revision;
    review_revision(&moderator, revision, Decision::Approve, "").unwrap();
    refused(review_revision(
        &admin(),
        revision,
        Decision::Reject,
        "zu spät",
    ));
    let character = guild.own_character(&actor(5), id).unwrap();
    assert_eq!(character.status, CharacterStatus::Approved);
    assert_eq!(character.level, 4);
    refused(guild.edit_character(&actor(5), id, sheet(20)));
}

#[test]
fn changes_during_a_review_are_listed() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let entry = |name: &str| Entry {
        kind: EntryKind::Spell,
        name: name.into(),
        homebrew: false,
    };
    let with = |names: &[&str]| Sheet {
        contents: Some(names.iter().map(|name| entry(name)).collect()),
        ..sheet(1)
    };
    let first = with(&["Licht", "Schild"]);
    let id = guild.create_character(&actor(5), first.clone());
    let id = id.unwrap().id;
    let approve = |revision| {
        let review = guild.review_character(&admin(), id, revision, Decision::Approve, "");
        review.unwrap()
    };
    let edit = |sheet| guild.edit_character(&actor(5), id, sheet).unwrap();
    edit(with(&["Licht", "Wunsch"]));
    let Review::Changed { seen, now } = approve(0) else {
        panic!("the change was not noticed");
    };
    let seen = seen.unwrap();
    let added: Vec<_> = now.entries_missing_in(&seen).collect();
    let removed: Vec<_> = seen.entries_missing_in(&now).collect();
    assert_eq!(
        (added, removed),
        (vec![&entry("Wunsch")], vec![&entry("Schild")])
    );

    // Too many versions later, only the fact is known.
    for _ in 0..5 {
        edit(with(&["Wunsch"]));
    }
    assert!(matches!(approve(0), Review::Changed { seen: None, .. }));
    // The last submissions were all the same.
    assert!(matches!(approve(2), Review::Decided(_)));
}

#[test]
fn level_up_only_on_request_and_paid_once() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let hero = world.character(5, 1);
    let player = actor(5);
    world.messages(5);
    guild.correct_xp(&admin(), hero.id, 9, "Start").unwrap();
    let missing = LevelCheck::Missing {
        missing: 1,
        cost: 10,
    };
    assert_eq!(guild.check_level_up(&player, hero.id).unwrap(), missing);
    refused(guild.start_level_up(&player, hero.id));
    refused(guild.correct_xp(&player, hero.id, 100, "bitte"));
    refused(guild.correct_xp(&admin(), hero.id, -10, "zu viel"));
    guild.correct_xp(&admin(), hero.id, 5, "Bonus").unwrap();
    // Earning XP sends nothing.
    assert!(world.messages(5).is_empty());

    guild.start_level_up(&player, hero.id).unwrap();
    let started = guild.own_character(&player, hero.id).unwrap();
    assert_eq!((started.level, started.xp), (1, 14));
    // The price stays as agreed.
    world.configure(|s| s.level_cost_base = 14);
    let done = guild.finish_level_up(&player, hero.id, None).unwrap();
    assert_eq!((done.level, done.xp), (2, 4));
    refused(guild.finish_level_up(&player, hero.id, None));
    let history = guild.history(hero.id, 10).unwrap();
    assert_eq!(history.iter().map(|e| e.amount).sum::<i64>(), 4);
    assert_eq!(history[0].balance, 4);
}

#[test]
fn linked_characters_need_the_matching_sheet() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let player = actor(5);
    let linked = |level, beyond| Sheet {
        beyond_id: Some(beyond),
        contents: Some(vec![]),
        ..sheet(level)
    };
    let id = guild.create_character(&player, linked(1, 77)).unwrap().id;
    guild
        .review_character(&admin(), id, 0, Decision::Approve, "")
        .unwrap();
    guild.correct_xp(&admin(), id, 10, "Start").unwrap();
    guild.start_level_up(&player, id).unwrap();
    // Failed attempts cost nothing and keep the request open.
    for wrong in [None, Some(linked(2, 78)), Some(linked(1, 77))] {
        refused(guild.finish_level_up(&player, id, wrong));
    }
    let done = guild.finish_level_up(&player, id, Some(linked(2, 77)));
    assert_eq!(done.map(|c| (c.level, c.xp)).unwrap(), (2, 0));
}

#[test]
fn quest_from_draft_to_reward() {
    let world = World::new(|s| {
        s.difficulty_percent.insert(Difficulty::Hard, 200);
        s.dm_xp_transfer = true;
    });
    let guild = &world.guild;
    let heroes: Vec<Character> = (5..8).map(|user| world.character(user, 3)).collect();
    refused(guild.create_quest(&actor(5), info()));
    let mut hard = info();
    hard.difficulty = Difficulty::Hard;
    let id = guild.create_quest(&dm(), hard).unwrap().id;
    // Drafts are hidden from players.
    refused(guild.quest(&actor(5), id));
    refused(guild.apply(&actor(5), id, heroes[0].id, ""));
    guild.publish_quest(&dm(), id).unwrap();

    for hero in &heroes {
        guild
            .apply(&actor(hero.owner), id, hero.id, "Spinnen")
            .unwrap();
    }
    refused(guild.apply(&actor(5), id, heroes[1].id, ""));
    refused(guild.start_quest(&dm(), id));
    refused(guild.select_players(&actor(5), id, &[5]));
    refused(guild.select_players(&dm(), id, &[5, 6, 7]));
    refused(guild.select_players(&dm(), id, &[9]));
    guild.select_players(&dm(), id, &[5, 6]).unwrap();
    assert!(world.messages(5).last().unwrap().contains("dabei"));
    guild.start_quest(&dm(), id).unwrap();
    assert!(world.messages(7).last().unwrap().contains("ohne dich"));
    refused(guild.withdraw(&actor(5), id));

    refused(guild.complete_quest(&dm(), id, 120, &[]));
    refused(guild.complete_quest(&dm(), id, 120, &[7]));
    let done = guild.complete_quest(&dm(), id, 120, &[5]).unwrap();
    refused(guild.complete_quest(&dm(), id, 120, &[5]));
    refused(guild.cancel_quest(&dm(), id));
    // (5 + 2 hours * 2) * 200 %; user 6 was absent.
    assert_eq!(done.result.unwrap().player_xp, 18);
    assert_eq!((world.xp(&heroes[0]), world.xp(&heroes[1])), (18, 0));
    assert_eq!(guild.account(2).unwrap().dm_xp, 14);
    assert!(world.messages(5).is_empty());
    // Personal notes do not survive the quest.
    let archived = guild.quest(&admin(), id).unwrap();
    assert!(archived.applications.iter().all(|a| a.note.is_empty()));
    assert!(guild.quests(&admin()).unwrap().is_empty());

    let own = world.character(2, 1);
    refused(guild.transfer_dm_xp(&dm(), own.id, 15));
    refused(guild.transfer_dm_xp(&dm(), heroes[0].id, 1));
    guild.transfer_dm_xp(&dm(), own.id, 10).unwrap();
    assert_eq!((world.xp(&own), guild.account(2).unwrap().dm_xp), (10, 4));
}

/// All four combinations of the two checks, at and around both limits.
#[test]
fn level_limits_are_inclusive_and_switchable() {
    for (check_min, check_max) in [(false, false), (true, false), (false, true), (true, true)] {
        let world = World::new(|s| {
            s.check_min_level = check_min;
            s.check_max_level = check_max;
        });
        let quest = world.open_quest(|q| (q.min_level, q.max_level) = (Some(3), Some(5)));
        for level in 2..=6 {
            let hero = world.character(100 + u64::from(level), level);
            let allowed = !(check_min && level < 3 || check_max && level > 5);
            let result = world.guild.apply(&actor(hero.owner), quest, hero.id, "");
            assert_eq!(result.is_ok(), allowed, "{check_min} {check_max} {level}");
        }
    }
    // Reversed limits matter only while both checks are on.
    let world = World::new(|s| s.check_min_level = true);
    let mut reversed = info();
    (reversed.min_level, reversed.max_level) = (Some(5), Some(3));
    let id = world.guild.create_quest(&dm(), reversed).unwrap().id;
    world.configure(|s| s.check_max_level = true);
    refused(world.guild.publish_quest(&dm(), id));
}

#[test]
fn applications_are_checked_again_after_changes() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let (low, high) = (world.character(5, 1), world.character(6, 4));
    let quest = world.open_quest(|q| q.max_level = Some(3));
    for hero in [&low, &high] {
        guild.apply(&actor(hero.owner), quest, hero.id, "").unwrap();
    }
    guild.select_players(&dm(), quest, &[5, 6]).unwrap();
    world.messages(6);

    // Switching the check on removes the character above the limit.
    world.configure(|s| s.check_max_level = true);
    assert_eq!(world.players(quest).0, [5]);
    assert!(world.messages(6)[0].contains("höchstens 3"));
    // Switching it off does not bring the application back.
    world.configure(|s| s.check_max_level = false);
    assert_eq!(world.players(quest).0, [5]);

    // A limit exactly at the level is fine; a retired character is not.
    world.configure(|s| s.check_max_level = true);
    let stricter = guild.edit_quest(&dm(), quest, |_, info| {
        info.max_level = Some(1);
        Ok(())
    });
    assert_eq!(stricter.unwrap().selected(), 1);
    guild.retire_character(&actor(5), low.id).unwrap();
    assert!(world.players(quest).0.is_empty());
    refused(guild.start_quest(&dm(), quest));
}

#[test]
fn a_level_up_can_end_an_application() {
    let world = World::new(|s| s.check_max_level = true);
    let guild = &world.guild;
    let hero = world.character(5, 3);
    let open = world.open_quest(|q| q.max_level = Some(3));
    let running = world.open_quest(|q| q.max_level = Some(3));
    for id in [open, running] {
        guild.apply(&actor(5), id, hero.id, "").unwrap();
    }
    guild.select_players(&dm(), running, &[5]).unwrap();
    guild.start_quest(&dm(), running).unwrap();
    guild.correct_xp(&admin(), hero.id, 10, "Start").unwrap();
    // Having enough XP does not count, only the confirmed level.
    guild.start_level_up(&actor(5), hero.id).unwrap();
    assert_eq!(world.players(open).0, [5]);
    guild.finish_level_up(&actor(5), hero.id, None).unwrap();
    assert!(world.players(open).0.is_empty());
    // Quests that have started stay as they are.
    assert_eq!(world.players(running).1, [5]);
}

#[test]
fn deadlines_choose_players_or_cancel() {
    let world = World::new(|s| {
        s.auto_select = true;
        s.min_players = 2;
    });
    let guild = &world.guild;
    refused(guild.create_quest(&dm(), info()));
    let full = world.open_quest(|q| q.min_players = 2);
    let empty = world.open_quest(|q| q.min_players = 2);
    for user in 5..8 {
        let hero = world.character(user, 1);
        guild.apply(&actor(user), full, hero.id, "").unwrap();
    }
    guild.process_due_quests(now()).unwrap();
    assert!(world.players(full).1.is_empty());

    guild.process_due_quests(now() + 25 * HOUR).unwrap();
    assert_eq!(world.status(empty), QuestStatus::Cancelled);
    assert_eq!(world.players(full).1, [5, 6]);

    // The waiting list moves up; without enough players the quest is off.
    guild.withdraw(&actor(5), full).unwrap();
    assert_eq!(world.players(full).1, [6, 7]);
    guild.withdraw(&actor(6), full).unwrap();
    guild.process_due_quests(now() + 49 * HOUR).unwrap();
    assert_eq!(world.status(full), QuestStatus::Cancelled);
    assert!(world.messages(7).last().unwrap().contains("abgesagt"));
}

#[test]
fn undelivered_messages_wait_in_the_inbox() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    world.character(5, 1);
    for pending in guild.pending_tasks().unwrap() {
        guild.move_to_inbox(pending.id).unwrap();
    }
    assert!(guild.pending_tasks().unwrap().is_empty());
    assert!(guild.read_inbox(6).unwrap().is_empty());
    // Reading alone deletes nothing, the answer may still get lost.
    let messages = guild.read_inbox(5).unwrap();
    assert_eq!(messages, guild.read_inbox(5).unwrap());
    assert_eq!(messages.len(), 1);
    guild.clear_inbox(5, &[]).unwrap();
    assert!(guild.has_inbox(5));
    guild.clear_inbox(6, &[messages[0].0]).unwrap();
    assert!(guild.has_inbox(5));
    guild.clear_inbox(5, &[messages[0].0]).unwrap();
    assert!(!guild.has_inbox(5));
}

#[test]
fn rules_are_published_explicitly_and_keep_versions() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let rule = |body: &str| RuleText {
        category: "Kampf".into(),
        title: "Flankieren".into(),
        body: body.into(),
    };
    refused(guild.draft_rule(&actor(5), None, &rule("a")));
    let first = guild.draft_rule(&admin(), None, &rule("Kein Vorteil"));
    let id = first.unwrap().id;
    assert!(guild.rules("").unwrap().is_empty());
    guild.publish_rule(&admin(), id).unwrap();
    refused(guild.publish_rule(&admin(), id));
    guild
        .draft_rule(&admin(), Some(id), &rule("Doch Vorteil"))
        .unwrap();
    // The draft does not change what players see.
    assert_eq!(guild.rules("KEIN").unwrap().len(), 1);
    let new = guild.publish_rule(&admin(), id).unwrap();
    assert_eq!(new.published().unwrap().number, 2);
    assert_eq!(new.versions[0].text.body, "Kein Vorteil");
    assert!(guild.rules("kein").unwrap().is_empty());
    guild.withdraw_rule(&admin(), id).unwrap();
    assert!(guild.rules("").unwrap().is_empty());
}

/// Simultaneous clicks must not pay twice.
#[test]
fn simultaneous_completion_pays_once() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let hero = world.character(5, 1);
    let quest = world.open_quest(|_| {});
    guild.apply(&actor(5), quest, hero.id, "").unwrap();
    guild.select_players(&dm(), quest, &[5]).unwrap();
    guild.start_quest(&dm(), quest).unwrap();
    let click = || guild.complete_quest(&dm(), quest, 60, &[5]).is_ok();
    let paid = std::thread::scope(|scope| {
        let clicks: Vec<_> = (0..8).map(|_| scope.spawn(click)).collect();
        let results = clicks.into_iter().map(|c| c.join().unwrap());
        results.filter(|ok| *ok).count()
    });
    assert_eq!((paid, world.xp(&hero)), (1, 7));
}

/// Records written by 0.1.0-alpha.2 must stay readable forever.
#[test]
fn records_of_the_first_release_are_understood() {
    let character = r#"{"id":1,"owner":5,"name":"Mira","classes":"Wizard 1","level":1,"status":"approved","beyond_id":null,"review_note":"","reviewed_by":1,"xp":9,"level_up":null}"#;
    let character: Character = serde_json::from_str(character).unwrap();
    assert!(character.goods.is_empty());
    // Without goods the record looks as before.
    let json = serde_json::to_string(&character).unwrap();
    assert!(!json.contains("goods"));

    let account: Account = serde_json::from_str(r#"{"user":2,"dm_xp":7}"#).unwrap();
    assert_eq!((account.dm_xp, account.goods.is_empty()), (7, true));

    let quest = r#"{"id":1,"dm":2,"status":"completed","info":{"title":"Drachenhort","description":"Ein Drache.","start":4102425000,"deadline":null,"minutes":180,"min_players":1,"max_players":2,"min_level":null,"max_level":null,"difficulty":"normal","warnings":"","hidden_warnings":""},"applications":[{"user":5,"character":1,"selected":true,"note":""}],"closed":true,"result":{"minutes":120,"present":[5],"player_xp":9,"dm_xp":7},"post":null}"#;
    let quest: Quest = serde_json::from_str(quest).unwrap();
    assert!(quest.campaign.is_none());
    assert!(quest.result.unwrap().currencies.is_empty());
}

#[test]
fn a_draft_with_an_old_deadline_is_not_published() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let mut old = info();
    old.deadline = Some(now() - HOUR);
    let id = guild.create_quest(&dm(), old).unwrap().id;
    refused(guild.publish_quest(&dm(), id));
    let edited = guild.edit_quest(&dm(), id, |_, info| {
        info.deadline = Some(now() + HOUR);
        Ok(())
    });
    edited.unwrap();
    guild.publish_quest(&dm(), id).unwrap();
    guild.process_due(now()).unwrap();
    assert_eq!(world.status(id), QuestStatus::Open);
}

#[test]
fn characters_on_a_running_quest_cannot_retire() {
    let world = World::new(|_| {});
    let guild = &world.guild;
    let hero = world.character(5, 1).id;
    let quest = world.open_quest(|_| {});
    guild.apply(&actor(5), quest, hero, "").unwrap();
    guild.select_players(&dm(), quest, &[5]).unwrap();
    guild.start_quest(&dm(), quest).unwrap();
    refused(guild.retire_character(&actor(5), hero));
    guild.complete_quest(&dm(), quest, 60, &[5]).unwrap();
    guild.retire_character(&actor(5), hero).unwrap();
}

#[test]
fn names_must_be_visible() {
    let world = World::new(|_| {});
    let named = |name: &str| {
        let sheet = Sheet {
            name: name.into(),
            ..sheet(1)
        };
        world.guild.create_character(&actor(5), sheet)
    };
    refused(named("\u{200b}\u{3164}"));
    named("👩\u{200d}🚀").unwrap();
}
