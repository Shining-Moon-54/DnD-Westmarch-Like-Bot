//! Character links and the check before a session.
mod world;

use westmarch_core::{
    beyond::{Entry, EntryKind},
    briefing::Checked,
    characters::{Character, Sheet},
    guild::{now, Task},
    quests::QuestInfo,
};
use world::{actor, dm, sheet, World, HOUR};

/// A quest in 48 hours with the linked character of player 5.
fn planned() -> (World, u64, Character) {
    let world = World::new(|s| {
        s.blocked_content.insert("wunsch".into());
        s.auto_select = true;
    });
    let guild = &world.guild;
    let linked = Sheet {
        beyond_id: Some(77),
        ..sheet(1)
    };
    let hero = world.approved(5, linked);
    let quest = world.open_quest(|_| {});
    guild.apply(&actor(5), quest, hero.id, "").unwrap();
    guild.select_players(&dm(), quest, &[5]).unwrap();
    (world, quest, hero)
}

/// Do what delivery does, with this sheet instead of D&D Beyond. Returns how
/// many briefings there were.
fn brief(world: &World, now: i64, loaded: Option<&Sheet>) -> usize {
    let guild = &world.guild;
    guild.process_due(now).unwrap();
    let mut briefings = 0;
    for pending in guild.pending_tasks().unwrap() {
        let Task::Brief { quest, characters } = pending.task else {
            continue;
        };
        briefings += 1;
        let characters = guild.briefing(quest, &characters).unwrap();
        let checked: Vec<_> = characters
            .into_iter()
            .map(|character| Checked {
                sheet: loaded.cloned(),
                character,
            })
            .collect();
        guild.finish_briefing(pending.id, quest, &checked).unwrap();
    }
    briefings
}

fn found(level: u8, spell: &str) -> Sheet {
    Sheet {
        beyond_id: Some(77),
        contents: Some(vec![Entry {
            kind: EntryKind::Spell,
            name: spell.into(),
            homebrew: false,
        }]),
        ..sheet(level)
    }
}

#[test]
fn the_dm_receives_the_links_once_and_nothing_else() {
    let (world, quest, hero) = planned();
    world.messages(2);
    world.messages(1);
    assert_eq!(brief(&world, now() + 46 * HOUR, None), 0);
    let soon = now() + 47 * HOUR + 60;
    assert_eq!(brief(&world, soon, Some(&found(1, "Licht"))), 1);
    assert_eq!(brief(&world, soon, None), 0);
    let messages = world.messages(2);
    let links: Vec<_> = messages.iter().filter(|m| m.contains("/77>")).collect();
    assert_eq!(links.len(), 1);
    assert!(!links[0].contains("⚠️") && !links[0].contains("⛔") && !links[0].contains("❔"));
    assert!(world.messages(1).is_empty());

    // Starting changes nothing; somebody who joins later is reported alone.
    world.guild.start_quest(&dm(), quest).unwrap();
    assert_eq!(brief(&world, soon, None), 0);
    assert_eq!(world.guild.briefing(quest, &[hero.id]).unwrap().len(), 1);
    assert!(world.guild.briefing(quest, &[99]).unwrap().is_empty());
}

#[test]
fn starting_early_sends_the_links_at_once() {
    let (world, quest, _) = planned();
    world.guild.start_quest(&dm(), quest).unwrap();
    assert_eq!(brief(&world, now(), None), 1);
    // The sheet could not be loaded, which only the DM has to know.
    assert!(world.messages(2).iter().any(|m| m.contains("❔")));
    assert!(!world.messages(1).iter().any(|m| m.contains("Mira")));
}

#[test]
fn quests_running_for_days_need_no_links() {
    let (world, quest, _) = planned();
    world.guild.start_quest(&dm(), quest).unwrap();
    // As after an update of the bot: started, but never briefed.
    assert_eq!(brief(&world, now() + 72 * HOUR, None), 0);
}

#[test]
fn a_new_date_is_checked_again() {
    let (world, quest, _) = planned();
    let soon = now() + 47 * HOUR + 60;
    assert_eq!(brief(&world, soon, None), 1);
    let change = |_: &_, info: &mut QuestInfo| {
        info.start += 24 * HOUR;
        Ok(())
    };
    world.guild.edit_quest(&dm(), quest, change).unwrap();
    assert_eq!(brief(&world, soon, None), 0);
    assert_eq!(brief(&world, soon + 24 * HOUR, None), 1);
}

#[test]
fn wrong_levels_and_blocked_contents_reach_dm_and_moderators() {
    let soon = now() + 47 * HOUR + 60;
    let is_report =
        |m: &String| m.contains("Level 3 auf D&D Beyond") && m.contains("Zauber: Wunsch");
    // Without a channel, whoever has approved the character is told.
    let (world, ..) = planned();
    brief(&world, soon, Some(&found(3, "Wunsch")));
    assert!(world.messages(2).iter().any(is_report));
    assert!(world.messages(1).iter().any(is_report));

    let (world, ..) = planned();
    world.configure(|s| s.moderator_channel = Some(88));
    brief(&world, soon, Some(&found(3, "Wunsch")));
    assert!(!world.messages(1).iter().any(is_report));
    let posts = world.guild.pending_tasks().unwrap().into_iter();
    let posts =
        posts.filter(|p| matches!(&p.task, Task::Post { channel: 88, text } if is_report(text)));
    assert_eq!(posts.count(), 1);
}

#[test]
fn long_reports_are_divided() {
    let (world, ..) = planned();
    let mut sheet = found(1, "Wunsch");
    let entry = sheet.contents.as_ref().unwrap()[0].clone();
    sheet.contents = Some(vec![entry; 100]);
    brief(&world, now() + 48 * HOUR - 60, Some(&sheet));
    let messages = world.messages(2);
    let blocked = messages.iter().map(|m| m.matches('⛔').count());
    assert_eq!(blocked.sum::<usize>(), 100);
    assert!(messages.iter().all(|m| m.chars().count() <= 2000));
}
