//! What the AI can propose to administrators, and carrying it out.
//!
//! NOTE: This list is the limit of the AI. Never add a command that hands out
//! rights, moves money or items, or shows secrets. Everything runs through the
//! same use cases as a click, with the rights of whoever confirms it.
use super::require_admin;
use crate::{
    config::Language,
    economy::{Good, Scope},
    guild::{refusal, require_feature, Actor, Guild},
    quests::QuestInfo,
    rules::RuleText,
    settings::{Difficulty, Feature},
    shop::{ItemText, Offer},
};
use anyhow::{bail, Result};
use serde::Deserialize;

const MAX_COMMANDS: usize = 20;

/// NOTE: The names are explained to the AI in `instructions`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Players see the rule only after somebody has published it.
    DraftRule {
        category: String,
        title: String,
        body: String,
    },
    /// The quest starts as a draft of the administrator.
    DraftQuest {
        title: String,
        description: String,
        /// Like `31.01.2027 19:30`.
        start: String,
        hours: f64,
        min_players: u32,
        max_players: u32,
        #[serde(default)]
        min_level: Option<u8>,
        #[serde(default)]
        max_level: Option<u8>,
    },
    /// Items for the inventory of characters. Existing names are skipped.
    AddItems {
        items: Vec<ItemText>,
    },
    OfferItem {
        item: String,
        currency: String,
        price: String,
        #[serde(default)]
        stock: Option<u64>,
    },
    SwitchFeature {
        feature: Feature,
        on: bool,
    },
    /// The module stays disabled. The caller loads and installs it.
    InstallModule {
        url: String,
        sha256: String,
    },
}

impl Command {
    /// Complete description, so that nobody confirms something unseen.
    pub fn text(&self, lang: Language) -> String {
        match self {
            Self::DraftRule {
                category,
                title,
                body,
            } => format!(
                "{} „{title}“ ({category})\n{body}",
                lang.text("Regel als Entwurf anlegen:", "Create a rule as draft:"),
            ),
            Self::DraftQuest {
                title,
                description,
                start,
                hours,
                min_players,
                max_players,
                min_level,
                max_level,
            } => {
                let level = |level: &Option<u8>| level.map_or("–".into(), |l| l.to_string());
                format!(
                    "{} „{title}“\n{start} · {hours} h · {} {min_players}–{max_players} · Level {} / {}\n{description}",
                    lang.text("Quest als Entwurf anlegen:", "Create a quest as draft:"),
                    lang.text("Spieler", "Players"),
                    level(min_level),
                    level(max_level),
                )
            }
            Self::AddItems { items } => {
                let mut text = lang
                    .text("In den Katalog aufnehmen:", "Add to the catalogue:")
                    .to_owned();
                for item in items {
                    let parts = [
                        &item.name,
                        &item.category,
                        &item.rarity,
                        &item.source,
                        &item.description,
                    ];
                    let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
                    let parts: Vec<_> = parts.iter().map(|p| p.as_str()).collect();
                    text.push_str(&format!("\n• {}", parts.join(" · ")));
                }
                text
            }
            Self::OfferItem {
                item,
                currency,
                price,
                stock,
            } => {
                let stock = stock.map_or(lang.text("unbegrenzt", "unlimited").into(), |s| {
                    s.to_string()
                });
                format!(
                    "{} „{item}“, {price} {currency}, {} {stock}",
                    lang.text("Im Shop anbieten:", "Offer in the shop:"),
                    lang.text("Vorrat", "stock"),
                )
            }
            Self::SwitchFeature { feature, on } => format!(
                "{} {}",
                if *on {
                    lang.text("Funktion einschalten:", "Switch on the feature:")
                } else {
                    lang.text("Funktion ausschalten:", "Switch off the feature:")
                },
                feature.id()
            ),
            Self::InstallModule { url, sha256 } => format!(
                "{} {url}\nSHA-256: `{sha256}`",
                lang.text(
                    "Modul installieren, bleibt ausgeschaltet:",
                    "Install a module, stays disabled:"
                ),
            ),
        }
    }
}

/// The commands the AI proposes, with a remark for the administrator.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub remark: String,
    pub commands: Vec<Command>,
}

pub(super) fn instructions(language: &str) -> String {
    format!(
        r#"You turn the order of an administrator of a Dungeons & Dragons community into commands for a Discord bot. Nothing happens before the administrator has confirmed the commands.
Answer only with a JSON object, without any other text:
{{"remark": "...", "commands": [...]}}
"remark" is a short note for the administrator in {language}. Use it to ask if something is missing, or to say that the order is not possible; "commands" is then empty. Never guess prices, dates or checksums. At most {MAX_COMMANDS} commands. Write texts for players in {language}, unless the order says otherwise.
Possible commands, with all fields; "?" marks fields that can be left out:
{{"do": "draft_rule", "category": "...", "title": "...", "body": "at most 1600 characters"}}
{{"do": "draft_quest", "title": "...", "description": "at most 1000 characters", "start": "31.01.2027 19:30", "hours": 3.5, "min_players": 3, "max_players": 5, "min_level"?: 1, "max_level"?: 4}}
{{"do": "add_items", "items": [{{"name": "...", "category"?: "...", "rarity"?: "...", "source"?: "...", "description"?: "..."}}]}}
{{"do": "offer_item", "item": "name from the catalogue or from add_items", "currency": "name", "price": "12.5", "stock"?: 3}}
{{"do": "switch_feature", "feature": "...", "on": true}}
{{"do": "install_module", "url": "https://github.com/...", "sha256": "..."}}
For install_module, the address and the checksum must both be in the order; copy them exactly."#
    )
}

/// Read what the AI has answered to `order`.
pub fn read_plan(answer: &str, order: &str) -> Result<Plan> {
    let unreadable = || {
        refusal(
            "Die KI hat nicht verständlich geantwortet. Bitte den Befehl anders formulieren.",
            "The answer of the AI was not understandable. Please phrase the order differently.",
        )
    };
    // Many models wrap the object in a code block or add a sentence.
    let (start, end) = answer
        .find('{')
        .zip(answer.rfind('}'))
        .ok_or_else(unreadable)?;
    let json = answer.get(start..=end).ok_or_else(unreadable)?;
    let plan: Plan = serde_json::from_str(json).map_err(|_| unreadable())?;
    if plan.commands.len() > MAX_COMMANDS {
        return Err(unreadable());
    }
    for command in &plan.commands {
        if let Command::InstallModule { url, sha256 } = command {
            // NOTE: The checksum proves that the administrator means exactly
            // this file. One from the AI would prove nothing.
            let is_ordered = |value: &str| {
                let mut words = order.split_whitespace();
                !value.is_empty() && words.any(|word| word == value)
            };
            if !is_ordered(url) || !is_ordered(sha256) {
                return Err(refusal(
                    "Zum Installieren eines Moduls bitte die Adresse bei GitHub und die SHA-256-Prüfsumme in den Befehl schreiben, jeweils durch Leerzeichen getrennt.",
                    "To install a module, please write its address on GitHub and the SHA-256 checksum into the order, separated by spaces.",
                ));
            }
        }
    }
    Ok(plan)
}

impl Guild {
    /// Carry out one confirmed command. Modules are the task of the caller.
    pub fn carry_out(&self, actor: &Actor, command: &Command) -> Result<()> {
        require_admin(actor)?;
        match command {
            Command::DraftRule {
                category,
                title,
                body,
            } => {
                let text = RuleText {
                    category: category.clone(),
                    title: title.clone(),
                    body: body.clone(),
                };
                self.draft_rule(actor, None, &text)?;
            }
            Command::DraftQuest {
                title,
                description,
                start,
                hours,
                min_players,
                max_players,
                min_level,
                max_level,
            } => {
                // Values out of range become 0 or the maximum, which are refused.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let minutes = (hours * 60.0).round() as u32;
                let info = QuestInfo {
                    title: title.clone(),
                    description: description.clone(),
                    start: self.settings().parse_time(start)?,
                    deadline: None,
                    minutes,
                    min_players: *min_players,
                    max_players: *max_players,
                    min_level: *min_level,
                    max_level: *max_level,
                    difficulty: Difficulty::Normal,
                    warnings: String::new(),
                    hidden_warnings: String::new(),
                };
                self.create_quest(actor, info)?;
            }
            Command::AddItems { items } => {
                self.add_items(actor, items.iter().cloned(), Scope::Character)?;
            }
            Command::OfferItem {
                item,
                currency,
                price,
                stock,
            } => self.offer_by_name(actor, item, currency, price, *stock)?,
            Command::SwitchFeature { feature, on } => {
                self.configure(actor, |settings| {
                    if !feature.is_optional() {
                        return Err(refusal(
                            "Charaktere, Quests und Regeln sind immer an.",
                            "Characters, quests and rules are always on.",
                        ));
                    }
                    if *on {
                        settings.features.insert(*feature);
                    } else {
                        settings.features.remove(feature);
                    }
                    Ok(())
                })?;
            }
            Command::InstallModule { .. } => bail!("Modules are installed by the caller"),
        }
        Ok(())
    }

    fn offer_by_name(
        &self,
        actor: &Actor,
        item: &str,
        currency: &str,
        price: &str,
        stock: Option<u64>,
    ) -> Result<()> {
        let missing = |name: &str| {
            refusal(
                format!("„{name}“ gibt es nicht."),
                format!("\"{name}\" does not exist."),
            )
        };
        let is_named =
            |name: &str, wanted: &str| name.to_lowercase() == wanted.trim().to_lowercase();
        // Otherwise it would seem that only the item is missing.
        require_feature(&self.settings(), Feature::Shop)?;
        let items = self.items()?;
        let found = items.iter().find(|i| is_named(&i.text.name, item));
        let found = found.ok_or_else(|| missing(item))?;
        let currencies = self.currencies()?;
        let paid = currencies.iter().find(|c| is_named(&c.name, currency));
        let paid = paid.ok_or_else(|| missing(currency))?;
        self.create_offer(
            actor,
            Offer {
                id: 0,
                good: Good::Item(found.id),
                currency: paid.id,
                price: paid.parse(price)?,
                stock,
                per_person: None,
                min_level: None,
                role: None,
                active: true,
            },
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/a/b/releases/download/v1/m.wasm";

    #[test]
    fn plans_are_read_even_with_text_around_them() {
        let answer = "Gern!\n```json\n{\"remark\": \"ok\", \"commands\": [{\"do\": \"switch_feature\", \"feature\": \"maps\", \"on\": true}]}\n```";
        let plan = read_plan(answer, "Karten an").unwrap();
        let on = Command::SwitchFeature {
            feature: Feature::Maps,
            on: true,
        };
        assert_eq!((plan.remark.as_str(), plan.commands), ("ok", vec![on]));
    }

    #[test]
    fn unknown_commands_are_refused() {
        for answer in [
            "Das geht nicht.",
            "} {",
            r#"{"commands": [{"do": "hand_out_rights", "role": 1}]}"#,
            r#"{"commands": [{"do": "switch_feature", "feature": "maps", "on": true, "also": 1}]}"#,
        ] {
            assert!(read_plan(answer, "").is_err(), "{answer}");
        }
    }

    #[test]
    fn modules_need_address_and_checksum_from_the_administrator() {
        let sum = "a".repeat(64);
        let answer = format!(
            r#"{{"commands": [{{"do": "install_module", "url": "{URL}", "sha256": "{sum}"}}]}}"#
        );
        assert!(read_plan(&answer, &format!("Installiere {URL} {sum}")).is_ok());
        for order in [
            "Installiere das Modul".to_owned(),
            format!("Installiere {URL}"),
            format!("Installiere {URL}x {sum}"),
        ] {
            assert!(read_plan(&answer, &order).is_err(), "{order}");
        }
    }
}
