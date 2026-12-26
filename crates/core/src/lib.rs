//! Discord-independent core: configuration, first-run setup, credential vault
//! and module registry. Frontends (CLI, setup website, Discord) only call into
//! this crate, so every rule is enforced in exactly one place.
#![forbid(unsafe_code)]

pub mod config;
pub mod modules;
pub mod setup;
pub mod vault;

// Community data: each file contains the types and the use cases of one topic.
pub mod beyond;
pub mod campaigns;
pub mod characters;
pub mod economy;
pub mod guild;
pub mod quests;
pub mod rules;
pub mod settings;
pub mod shop;
pub mod store;

/// Visible attribution required by the project license. Keep it in every UI.
pub const ORIGINAL: &str = "https://github.com/Shining-Moon-54/DnD-Westmarch-Like-Bot";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
