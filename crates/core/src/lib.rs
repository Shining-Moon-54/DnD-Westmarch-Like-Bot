//! Discord-independent core: configuration, first-run setup, credential vault
//! and module registry. Frontends (CLI, setup website, Discord) only call into
//! this crate, so every rule is enforced in exactly one place.
#![forbid(unsafe_code)]

pub mod config;
pub mod modules;
pub mod programs;
pub mod setup;
pub mod vault;

// Community data: each file contains the types and the use cases of one topic.
pub mod ai;
pub mod auctions;
pub mod backups;
pub mod beyond;
pub mod boundaries;
pub mod briefing;
pub mod campaigns;
pub mod characters;
pub mod crafting;
pub mod economy;
pub mod guild;
pub mod maps;
pub mod quests;
pub mod rules;
pub mod settings;
pub mod shop;
pub mod store;
pub mod summary;
pub mod test_mode;
pub mod tiles;
pub mod trade;

/// Visible attribution required by the project license. Keep it in every UI.
pub const ORIGINAL: &str = "https://github.com/Shining-Moon-54/DnD-Westmarch-Like-Bot";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
