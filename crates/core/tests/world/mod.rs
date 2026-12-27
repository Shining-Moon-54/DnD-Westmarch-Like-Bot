//! A small community for the tests, shared by all test files.
// Every test file uses only a part of it.
#![allow(dead_code)]
#[path = "server.rs"]
pub mod server;

use anyhow::Result;
use westmarch_core::{
    characters::{Character, Decision, Review, Sheet},
    guild::{now, Actor, Guild, Refusal, Task},
    quests::{QuestInfo, QuestStatus},
    settings::{Difficulty, Feature, Reward, Settings},
};

pub const HOUR: i64 = 3600;

pub fn actor(user: u64) -> Actor {
    Actor {
        user,
        ..Actor::default()
    }
}

pub fn admin() -> Actor {
    Actor {
        admin: true,
        ..actor(1)
    }
}

pub fn dm() -> Actor {
    Actor {
        roles: vec![20],
        ..actor(2)
    }
}

pub struct World {
    pub guild: Guild,
    _dir: tempfile::TempDir,
}

impl World {
    /// Everything is switched on, a level costs 10 XP.
    pub fn new(change: impl FnOnce(&mut Settings)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let guild = match std::env::var("WESTMARCH_TEST_POSTGRES") {
            Ok(address) => Guild::new(server::empty(&address), dir.path().join("maps")).unwrap(),
            Err(_) => Guild::open(&dir.path().join("test.redb")).unwrap(),
        };
        let world = Self { guild, _dir: dir };
        world.configure(|s| {
            s.features = Feature::OPTIONAL.into();
            s.dm_role = Some(20);
            s.level_cost_base = 10;
            s.player_reward = Reward {
                per_quest: 5,
                per_hour: 2,
            };
            s.dm_reward.per_quest = 7;
            change(s);
        });
        world
    }

    pub fn configure(&self, change: impl FnOnce(&mut Settings)) {
        let change = |settings: &mut Settings| {
            change(settings);
            Ok(())
        };
        self.guild.configure(&admin(), change).unwrap();
    }

    /// An approved character.
    pub fn character(&self, user: u64, level: u8) -> Character {
        self.approved(user, sheet(level))
    }

    pub fn approved(&self, user: u64, sheet: Sheet) -> Character {
        let new = self.guild.create_character(&actor(user), sheet);
        let review =
            self.guild
                .review_character(&admin(), new.unwrap().id, 0, Decision::Approve, "");
        match review.unwrap() {
            Review::Decided(character) => character,
            changed => panic!("{changed:?}"),
        }
    }

    pub fn open_quest(&self, change: impl FnOnce(&mut QuestInfo)) -> u64 {
        let mut info = info();
        change(&mut info);
        let id = self.guild.create_quest(&dm(), info).unwrap().id;
        self.guild.publish_quest(&dm(), id).unwrap();
        id
    }

    /// Texts sent to a person since the last call.
    pub fn messages(&self, user: u64) -> Vec<String> {
        let mut texts = Vec::new();
        for pending in self.guild.pending_tasks().unwrap() {
            match pending.task {
                Task::Notify { user: to, text } if to == user => {
                    self.guild.finish_task(pending.id).unwrap();
                    texts.push(text);
                }
                _ => {}
            }
        }
        texts
    }

    /// Users with an application, and those with a place.
    pub fn players(&self, quest: u64) -> (Vec<u64>, Vec<u64>) {
        let quest = self.guild.quest(&admin(), quest).unwrap();
        let users = |f: fn(bool) -> bool| {
            let matching = quest.applications.iter().filter(|a| f(a.selected));
            matching.map(|a| a.user).collect()
        };
        (users(|_| true), users(|selected| selected))
    }

    pub fn status(&self, quest: u64) -> QuestStatus {
        self.guild.quest(&admin(), quest).unwrap().status
    }

    pub fn xp(&self, character: &Character) -> u64 {
        let owner = actor(character.owner);
        self.guild.own_character(&owner, character.id).unwrap().xp
    }
}

pub fn sheet(level: u8) -> Sheet {
    Sheet {
        name: "Mira".into(),
        classes: format!("Wizard {level}"),
        level,
        beyond_id: None,
        contents: None,
    }
}

pub fn info() -> QuestInfo {
    QuestInfo {
        title: "Drachenhort".into(),
        description: "Ein Drache.".into(),
        start: now() + 48 * HOUR,
        deadline: Some(now() + 24 * HOUR),
        minutes: 180,
        min_players: 1,
        max_players: 2,
        min_level: None,
        max_level: None,
        difficulty: Difficulty::Normal,
        warnings: String::new(),
        hidden_warnings: String::new(),
    }
}

/// The request must be refused with an explanation, not fail technically.
#[track_caller]
/// Returns the German explanation.
pub fn refused<T>(result: Result<T>) -> String {
    let error = result.err().expect("should have been refused");
    match error.downcast::<Refusal>() {
        Ok(refusal) => refusal.de,
        Err(error) => panic!("{error:#}"),
    }
}
