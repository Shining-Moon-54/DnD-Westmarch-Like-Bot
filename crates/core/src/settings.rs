//! Everything the administrator can configure for the community.
use crate::{
    auctions,
    backups::BackupSettings,
    config::Language,
    guild::{refusal, require, Actor, Guild, Time},
    quests,
    store::{Read, Record, WriteTx},
    trade,
};
use anyhow::Result;
use jiff::{civil::DateTime, tz::TimeZone, Timestamp};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, PoisonError},
};

/// Discord menus show at most 25 entries.
pub const MAX_CHARACTERS: u32 = 25;
const MAX_PORTALS: usize = 10;

/// Parts of the bot. NOTE: Characters, quests and rules are always on (decision
/// of the owner). All others are optional, and new ones start switched off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    Characters,
    /// Needs characters, because only approved characters may join.
    Quests,
    Rules,
    /// Currencies and exchange. Needs characters, because they own goods.
    Economy,
    /// Items and offers. Needs currencies for the prices.
    Shop,
    /// Needs quests, because they drive the story.
    Campaigns,
    /// Direct trading. Needs items, like the next two.
    Trade,
    Auctions,
    Crafting,
    Maps,
    /// Players may use the website, too. Can be offered to the internet.
    PlayerWebsite,
    /// Questions for everyone, orders for administrators. The operator chooses
    /// the provider in the terminal.
    Ai,
    /// Automatic backups. Those by hand always work.
    Backups,
    /// Look for new versions every day and mention them. Installs nothing.
    UpdateHints,
}

impl Feature {
    pub const OPTIONAL: [Self; 11] = [
        Self::Economy,
        Self::Shop,
        Self::Campaigns,
        Self::Trade,
        Self::Auctions,
        Self::Crafting,
        Self::Maps,
        Self::PlayerWebsite,
        Self::Ai,
        Self::Backups,
        Self::UpdateHints,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Characters => "characters",
            Self::Quests => "quests",
            Self::Rules => "rules",
            Self::Economy => "economy",
            Self::Shop => "shop",
            Self::Campaigns => "campaigns",
            Self::Trade => "trade",
            Self::Auctions => "auctions",
            Self::Crafting => "crafting",
            Self::Maps => "maps",
            Self::PlayerWebsite => "player_website",
            Self::Ai => "ai",
            Self::Backups => "backups",
            Self::UpdateHints => "update_hints",
        }
    }

    pub fn is_optional(self) -> bool {
        Self::OPTIONAL.contains(&self)
    }

    fn requires(self) -> Option<Self> {
        match self {
            Self::Characters | Self::Rules | Self::Maps | Self::PlayerWebsite => None,
            Self::Ai | Self::Backups | Self::UpdateHints => None,
            Self::Quests | Self::Economy => Some(Self::Characters),
            Self::Shop => Some(Self::Economy),
            Self::Campaigns => Some(Self::Quests),
            Self::Trade | Self::Auctions | Self::Crafting => Some(Self::Shop),
        }
    }
}

/// What administrators can hand out to roles.
///
/// NOTE: Settings, currencies, modules, the website, orders to the AI and handing
/// out rights are missing on purpose: they always stay with administrators (decision of the
/// owner). Never add a right for one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Right {
    ReviewCharacters,
    OfferQuests,
    ManageQuests,
    EditRules,
    ShapeCampaigns,
    CorrectAccounts,
    ManageShop,
    ManageRecipes,
    CancelAuctions,
    EditMaps,
}

impl Right {
    pub const ALL: [Self; 10] = [
        Self::ReviewCharacters,
        Self::OfferQuests,
        Self::ManageQuests,
        Self::EditRules,
        Self::ShapeCampaigns,
        Self::CorrectAccounts,
        Self::ManageShop,
        Self::ManageRecipes,
        Self::CancelAuctions,
        Self::EditMaps,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::ReviewCharacters => "review_characters",
            Self::OfferQuests => "offer_quests",
            Self::ManageQuests => "manage_quests",
            Self::EditRules => "edit_rules",
            Self::ShapeCampaigns => "shape_campaigns",
            Self::CorrectAccounts => "correct_accounts",
            Self::ManageShop => "manage_shop",
            Self::ManageRecipes => "manage_recipes",
            Self::CancelAuctions => "cancel_auctions",
            Self::EditMaps => "edit_maps",
        }
    }

    /// Whether DMs have this right too, as long as nothing else is chosen.
    pub fn is_for_dms(self) -> bool {
        matches!(
            self,
            Self::OfferQuests | Self::ShapeCampaigns | Self::EditMaps
        )
    }

    /// The part of the bot this right belongs to.
    pub fn feature(self) -> Feature {
        match self {
            Self::ReviewCharacters => Feature::Characters,
            Self::OfferQuests | Self::ManageQuests => Feature::Quests,
            Self::EditRules => Feature::Rules,
            Self::ShapeCampaigns => Feature::Campaigns,
            Self::CorrectAccounts => Feature::Economy,
            Self::ManageShop => Feature::Shop,
            Self::ManageRecipes => Feature::Crafting,
            Self::CancelAuctions => Feature::Auctions,
            Self::EditMaps => Feature::Maps,
        }
    }

    pub fn text(self, lang: Language) -> &'static str {
        let (de, en) = match self {
            Self::ReviewCharacters => (
                "Charaktere prüfen, XP korrigieren",
                "Review characters, correct XP",
            ),
            Self::OfferQuests => ("Quests ausschreiben", "Offer quests"),
            Self::ManageQuests => ("Quests anderer verwalten", "Manage quests of others"),
            Self::EditRules => ("Regeln bearbeiten", "Edit rules"),
            Self::ShapeCampaigns => ("Kampagnen gestalten", "Shape campaigns"),
            Self::CorrectAccounts => (
                "Konten ansehen und korrigieren",
                "View and correct accounts",
            ),
            Self::ManageShop => ("Katalog und Shop verwalten", "Manage catalogue and shop"),
            Self::ManageRecipes => ("Rezepte verwalten", "Manage recipes"),
            Self::CancelAuctions => ("Auktionen anderer abbrechen", "Cancel auctions of others"),
            Self::EditMaps => ("Karten bearbeiten", "Edit maps"),
        };
        lang.text(de, en)
    }
}

/// XP for one side (players or DM): a fixed amount plus an amount per hour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reward {
    pub per_quest: u64,
    pub per_hour: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
    Deadly,
}

/// Where a request to the website comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    LocalNetwork,
    Internet,
}

/// Website of the bot. In the local network it is on from the start and serves
/// administrators; `Feature::PlayerWebsite` opens it for players as well.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebsiteSettings {
    pub enabled: bool,
    /// Preferred port. Another one is used while it is taken.
    pub port: u16,
    /// Address on the internet, e.g. `westmarch.example.org`. Without it, the
    /// website stays in the local network.
    pub domain: Option<String>,
    /// Where the router sends requests for port 443 of the domain. There is no
    /// replacement if it is taken, because the router knows only this one.
    pub public_port: u16,
    /// Portals of others that may use the interface (API), for example
    /// `https://portal.example.org`. NOTE: Each can do everything its visitors
    /// may do after signing in there, so only administrators choose them.
    pub portals: BTreeSet<String>,
}

impl Default for WebsiteSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            port: 8088,
            domain: None,
            public_port: 8443,
            portals: BTreeSet::new(),
        }
    }
}

/// How often the AI can be used within a day (UTC), because each time may cost
/// money. Orders count too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub per_person: u32,
    /// For everyone together.
    pub per_day: u32,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            per_person: 20,
            per_day: 200,
        }
    }
}

/// The address of a portal in the notation of browsers, without a path.
pub fn parse_portal(text: &str) -> Result<String> {
    let text = text.trim().trim_end_matches('/').to_ascii_lowercase();
    let wrong = || {
        refusal(
            format!("„{text}“ geht nicht. Portale bitte so eingeben: https://portal.example.org"),
            format!("\"{text}\" does not work. Please enter portals like this: https://portal.example.org"),
        )
    };
    let (scheme, host) = text.split_once("://").ok_or_else(wrong)?;
    let (name, port) = match host.split_once(':') {
        Some((name, port)) => (name, Some(port.parse::<u16>().map_err(|_| wrong())?)),
        None => (host, None),
    };
    match (scheme, name) {
        // Browsers treat the own computer as secure. For trying out a portal.
        ("http", "localhost" | "127.0.0.1") => {}
        ("https", _) => {
            parse_domain(name).map_err(|_| wrong())?;
        }
        _ => return Err(wrong()),
    }
    // Browsers leave out the usual port of the scheme.
    let port = port.filter(|port| *port != if scheme == "https" { 443 } else { 80 });
    let port = port.map(|port| format!(":{port}")).unwrap_or_default();
    Ok(format!("{scheme}://{name}{port}"))
}

/// The name in `text`, which may also be a complete address.
pub fn parse_domain(text: &str) -> Result<String> {
    let text = text.trim().to_ascii_lowercase();
    let name = text.strip_prefix("https://").unwrap_or(&text);
    let name = name.strip_suffix('/').unwrap_or(name);
    let is_label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    // NOTE: Certificates are not available for numeric addresses. Their last
    // part is a number, that of a domain never is.
    let last = name.rsplit('.').next().unwrap_or_default();
    let is_domain = name.len() <= 253
        && name.contains('.')
        && name.split('.').all(is_label)
        && !last.bytes().all(|b| b.is_ascii_digit());
    require(
        is_domain,
        "Bitte nur den Namen der Domain eingeben, zum Beispiel westmarch.example.org. Eine IP-Adresse geht nicht.",
        "Please enter only the name of the domain, for example westmarch.example.org. An IP address does not work.",
    )?;
    Ok(name.to_owned())
}

/// What administrators have chosen for one module.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModuleSettings {
    /// Where the module may write.
    pub channel: Option<u64>,
    /// Website or database it may use, ending with `/`. NOTE: The module chooses
    /// only what comes after it.
    pub website: Option<String>,
}

/// An address like `https://example.org/api/`. Without encryption only on the
/// computer of the bot itself.
pub fn parse_website(text: &str) -> Result<String> {
    let text = text.trim();
    let start = text.find("://").map_or(0, |place| place + 3);
    let end = text[start..].find('/').map_or(text.len(), |p| start + p);
    let (server, path) = text.split_at(end);
    let path = path.trim_matches('/');
    let is_simple = |b: u8| b.is_ascii_alphanumeric() || b"-_./~".contains(&b);
    let is_path =
        path.bytes().all(is_simple) && path.split('/').all(|part| part != "." && part != "..");
    // Portals have the same rules for the first part.
    let server = parse_portal(server).ok().filter(|_| is_path);
    let server = server.ok_or_else(|| {
        refusal(
            "Die Adresse bitte so eingeben: https://example.org/api",
            "Please enter the address like this: https://example.org/api",
        )
    })?;
    let slash = if path.is_empty() { "" } else { "/" };
    Ok(format!("{server}/{path}{slash}"))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: Language,
    /// Optional features that are switched on. NOTE: Ask `has` instead, because
    /// older databases also list some of those that are always on.
    pub features: BTreeSet<Feature>,
    pub moderator_role: Option<u64>,
    pub dm_role: Option<u64>,
    /// Roles with a certain right. Without an entry, the moderators have it and
    /// sometimes the DMs; an empty list leaves it to administrators.
    pub rights: BTreeMap<Right, BTreeSet<u64>>,
    /// Channel for public quest posts.
    pub quest_channel: Option<u64>,
    /// IANA name, e.g. `Europe/Berlin`. Used for dates that people type in.
    pub time_zone: String,
    /// No quest may ask for or start with fewer players.
    pub min_players: u32,
    pub check_min_level: bool,
    pub check_max_level: bool,
    /// Choose players in order of application if the DM has not chosen.
    pub auto_select: bool,
    pub max_level: u8,
    /// XP for level 1 to 2; 0 means that the costs are not configured yet.
    pub level_cost_base: u64,
    /// Additional XP for every further level.
    pub level_cost_step: u64,
    /// Individual costs, by the level a character is leaving.
    pub level_costs: BTreeMap<u8, u64>,
    pub player_reward: Reward,
    pub dm_reward: Reward,
    /// Percent of the reward; 100 if not listed.
    pub difficulty_percent: BTreeMap<Difficulty, u32>,
    /// Names of content for the character report, in lower case. The word
    /// `homebrew` stands for all homebrew.
    pub allowed_content: BTreeSet<String>,
    pub blocked_content: BTreeSet<String>,
    /// Forum channel for published rules.
    pub rules_forum: Option<u64>,
    /// Text channel for hints to the moderators.
    pub moderator_channel: Option<u64>,
    /// May DMs give their DM XP to their own characters?
    pub dm_xp_transfer: bool,
    /// Characters per person; more places can be sold in the shop. `None`
    /// allows as many as Discord can show.
    pub character_slots: Option<u32>,
    /// Percent of traded currencies that disappear as fee.
    pub trade_fee_percent: u32,
    /// May people trade between their own characters?
    pub trade_own_account: bool,
    pub auction_fee_percent: u32,
    /// How much higher the next bid must be, at least one unit.
    pub auction_step_percent: u32,
    pub auction_max_hours: u32,
    /// May people bid on their own auctions? Independent of trading.
    pub auction_own_account: bool,
    pub website: WebsiteSettings,
    pub ai: AiSettings,
    pub backups: BackupSettings,
    /// This is a copy on a test server. Set only by `Guild::set_test`.
    pub test: bool,
    /// By module ID. Stays when a module is removed, like its data.
    pub modules: BTreeMap<String, ModuleSettings>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::De,
            features: BTreeSet::new(),
            moderator_role: None,
            dm_role: None,
            rights: BTreeMap::new(),
            quest_channel: None,
            time_zone: "Europe/Berlin".into(),
            min_players: 1,
            check_min_level: false,
            check_max_level: false,
            auto_select: false,
            max_level: 20,
            level_cost_base: 0,
            level_cost_step: 0,
            level_costs: BTreeMap::new(),
            player_reward: Reward::default(),
            dm_reward: Reward::default(),
            difficulty_percent: BTreeMap::new(),
            allowed_content: BTreeSet::new(),
            blocked_content: BTreeSet::new(),
            rules_forum: None,
            moderator_channel: None,
            dm_xp_transfer: false,
            character_slots: None,
            trade_fee_percent: 0,
            trade_own_account: false,
            auction_fee_percent: 0,
            auction_step_percent: 0,
            auction_max_hours: 7 * 24,
            auction_own_account: false,
            website: WebsiteSettings::default(),
            ai: AiSettings::default(),
            backups: BackupSettings::default(),
            test: false,
            modules: BTreeMap::new(),
        }
    }
}

impl Record for Settings {
    const KIND: &'static str = "settings";
    /// There is only one server per bot.
    fn id(&self) -> u64 {
        0
    }
}

pub(crate) fn load(tx: &impl Read) -> Result<Settings> {
    Ok(tx.find(0)?.unwrap_or_default())
}

impl Settings {
    /// Whether people can use this part of the bot.
    pub fn has(&self, feature: Feature) -> bool {
        !feature.is_optional() || self.features.contains(&feature)
    }

    pub fn module(&self, id: &str) -> ModuleSettings {
        self.modules.get(id).cloned().unwrap_or_default()
    }

    /// NOTE: The only rule for who may use the website. Checked again for
    /// every request, so a lost permission or switching it off works at once.
    pub fn website_is_open_for(&self, actor: &Actor, origin: Origin) -> bool {
        let players = self.has(Feature::PlayerWebsite);
        match origin {
            Origin::LocalNetwork => self.website.enabled && (players || actor.admin),
            Origin::Internet => self.public_domain().is_some(),
        }
    }

    /// The domain, if the website is offered to the internet.
    pub fn public_domain(&self) -> Option<&str> {
        let domain = self.website.domain.as_deref();
        domain.filter(|_| self.has(Feature::PlayerWebsite))
    }

    fn validate(&self) -> Result<()> {
        TimeZone::get(&self.time_zone).map_err(|_| {
            refusal(
                "Unbekannte Zeitzone, Beispiel: Europe/Berlin.",
                "Unknown time zone, example: Europe/Berlin.",
            )
        })?;
        require(
            (1..=25).contains(&self.min_players),
            "Die Mindestzahl an Spielern muss zwischen 1 und 25 liegen.",
            "The minimum number of players must be between 1 and 25.",
        )?;
        require(
            (1..=100).contains(&self.max_level),
            "Das Höchstlevel muss zwischen 1 und 100 liegen.",
            "The maximum level must be between 1 and 100.",
        )?;
        require(
            self.character_slots
                .is_none_or(|slots| (1..=MAX_CHARACTERS).contains(&slots)),
            "Die Zahl der Charaktere muss zwischen 1 und 25 liegen.",
            "The number of characters must be between 1 and 25.",
        )?;
        require(
            self.website.port > 0 && self.website.public_port > 0,
            "Der Port muss zwischen 1 und 65535 liegen.",
            "The port must be between 1 and 65535.",
        )?;
        require(
            self.website.port != self.website.public_port,
            "Die Webseite braucht im Internet einen anderen Port als im lokalen Netzwerk.",
            "The website needs different ports for the internet and the local network.",
        )?;
        if let Some(domain) = &self.website.domain {
            parse_domain(domain)?;
        }
        require(
            self.website.portals.len() <= MAX_PORTALS,
            "Höchstens zehn Portale sind möglich.",
            "At most ten portals are possible.",
        )?;
        require(
            (1..=30).contains(&self.backups.every_days) && (1..=100).contains(&self.backups.keep),
            "Sicherungen gehen alle 1 bis 30 Tage, behalten lassen sich 1 bis 100.",
            "Backups are possible every 1 to 30 days, and 1 to 100 of them can be kept.",
        )?;
        let percents = [
            self.trade_fee_percent,
            self.auction_fee_percent,
            self.auction_step_percent,
        ];
        require(
            percents.iter().all(|p| *p <= 100),
            "Gebühren und Gebotsschritte gehen von 0 bis 100 %.",
            "Fees and bid steps range from 0 to 100 %.",
        )?;
        require(
            (1..=60 * 24).contains(&self.auction_max_hours),
            "Auktionen dürfen höchstens 1440 Stunden (60 Tage) dauern.",
            "Auctions can take at most 1440 hours (60 days).",
        )?;
        // Far above any sensible value, but small enough for safe arithmetic.
        let amounts = [
            self.level_cost_base,
            self.level_cost_step,
            self.player_reward.per_quest,
            self.player_reward.per_hour,
            self.dm_reward.per_quest,
            self.dm_reward.per_hour,
        ];
        require(
            amounts
                .iter()
                .chain(self.level_costs.values())
                .all(|v| *v <= 1_000_000)
                && self.difficulty_percent.values().all(|v| *v <= 1000),
            "Ein Wert ist zu groß (höchstens 1.000.000 XP bzw. 1000 %).",
            "A value is too large (at most 1,000,000 XP or 1000 %).",
        )?;
        let content = self.allowed_content.iter().chain(&self.blocked_content);
        require(
            content.count() <= 2000,
            "Die Inhaltslisten sind zu lang.",
            "The content lists are too long.",
        )?;
        for feature in &self.features {
            if let Some(needed) = feature.requires().filter(|f| !self.has(*f)) {
                return Err(refusal(
                    format!(
                        "Zuerst „{}“ einschalten bzw. „{}“ ausschalten.",
                        needed.id(),
                        feature.id()
                    ),
                    format!(
                        "Enable \"{}\" first or disable \"{}\".",
                        needed.id(),
                        feature.id()
                    ),
                ));
            }
        }
        Ok(())
    }

    /// XP for leaving `level`, or `None` if that is not possible.
    pub fn level_cost(&self, level: u8) -> Option<u64> {
        if level >= self.max_level {
            return None;
        }
        if let Some(cost) = self.level_costs.get(&level) {
            return Some(*cost);
        }
        let steps = u64::from(level.saturating_sub(1));
        (self.level_cost_base > 0).then(|| self.level_cost_base + self.level_cost_step * steps)
    }

    /// Reward for a quest, rounded down to whole XP.
    pub fn reward(&self, reward: Reward, difficulty: Difficulty, minutes: u32) -> u64 {
        let percent = self
            .difficulty_percent
            .get(&difficulty)
            .copied()
            .unwrap_or(100);
        // Multiply before dividing, so that only the final result is rounded.
        let sixtieths = reward.per_quest * 60 + reward.per_hour * u64::from(minutes);
        sixtieths * u64::from(percent) / 6000
    }

    /// Understand a date like `2027-01-31 19:30` or `31.01.2027 19:30`.
    pub fn parse_time(&self, input: &str) -> Result<Time> {
        let input = input.trim();
        let civil = ["%Y-%m-%d %H:%M", "%d.%m.%Y %H:%M"]
            .iter()
            .find_map(|format| DateTime::strptime(format, input).ok())
            .ok_or_else(|| {
                refusal(
                    "Datum bitte so eingeben: 31.01.2027 19:30",
                    "Please enter the date like this: 2027-01-31 19:30",
                )
            })?;
        Ok(civil.in_tz(&self.time_zone)?.timestamp().as_second())
    }

    /// The reverse of `parse_time`, for editing.
    pub fn format_time(&self, time: Time) -> Result<String> {
        let zoned = Timestamp::from_second(time)?.in_tz(&self.time_zone)?;
        let format = self.language.text("%d.%m.%Y %H:%M", "%Y-%m-%d %H:%M");
        Ok(zoned.strftime(format).to_string())
    }
}

impl Guild {
    /// The current settings, from memory.
    pub fn settings(&self) -> Arc<Settings> {
        Arc::clone(&self.settings.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Save changed settings and update the copy in memory.
    pub(crate) fn change_settings(
        &self,
        change: impl FnOnce(&mut WriteTx, &mut Settings) -> Result<()>,
    ) -> Result<Arc<Settings>> {
        // NOTE: Locked until the end, so that two changes at the same time
        // cannot leave the older one in memory.
        let _order = self.settings_order.lock();
        let settings = self.db.write(|tx| {
            let mut settings = load(tx)?;
            change(tx, &mut settings)?;
            Ok(settings)
        })?;
        let settings = Arc::new(settings);
        *self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Arc::clone(&settings);
        Ok(settings)
    }

    /// Take over the language chosen during setup.
    pub fn set_language(&self, language: Language) -> Result<()> {
        if self.settings().language != language {
            self.change_settings(|tx, settings| {
                settings.language = language;
                tx.save(settings)
            })?;
        }
        Ok(())
    }

    /// Switch on what was chosen during setup, and whatever it depends on.
    pub fn choose_features(&self, chosen: impl IntoIterator<Item = Feature>) -> Result<()> {
        let mut features = BTreeSet::new();
        for feature in chosen {
            let needed = std::iter::successors(Some(feature), |f| f.requires());
            features.extend(needed.filter(|f| f.is_optional()));
        }
        self.change_settings(|tx, settings| {
            settings.features.extend(features);
            tx.save(settings)
        })?;
        Ok(())
    }

    /// Change settings as administrator. Returns the new settings.
    pub fn configure(
        &self,
        actor: &Actor,
        change: impl FnOnce(&mut Settings) -> Result<()>,
    ) -> Result<Arc<Settings>> {
        require(
            actor.admin,
            "Einstellungen dürfen nur Administratoren ändern.",
            "Only administrators can change settings.",
        )?;
        self.change_settings(|tx, settings| {
            change(settings)?;
            settings.validate()?;
            tx.save(settings)?;
            // NOTE: Goods must not stay locked up in a feature that is off.
            if !settings.has(Feature::Trade) {
                trade::give_back_all(tx)?;
            }
            if !settings.has(Feature::Auctions) {
                auctions::cancel_all(tx)?;
            }
            // Changed level limits also apply to existing applications.
            quests::recheck_open_quests(tx)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_costs_follow_table_then_formula() {
        let mut settings = Settings::default();
        assert_eq!(settings.level_cost(1), None);
        settings.level_cost_base = 10;
        settings.level_cost_step = 5;
        settings.level_costs.insert(3, 14);
        assert_eq!(settings.level_cost(1), Some(10));
        assert_eq!(settings.level_cost(3), Some(14));
        assert_eq!(settings.level_cost(4), Some(25));
        assert_eq!(settings.level_cost(20), None);
    }

    #[test]
    fn domains_are_understood() {
        for text in ["Westmarch.Example.org", " https://westmarch.example.org/ "] {
            assert_eq!(parse_domain(text).unwrap(), "westmarch.example.org");
        }
        let wrong = [
            "",
            "localhost",
            "203.0.113.5",
            "[2001:db8::1]",
            "a..org",
            "-a.org",
            "a.org:8443",
            "a.org/page",
            "http://a.org",
            "münchen.de",
            "a b.org",
        ];
        for text in wrong {
            assert!(parse_domain(text).is_err(), "{text}");
        }
    }

    #[test]
    fn portals_are_understood() {
        for (text, portal) in [
            ("https://Portal.example.org/", "https://portal.example.org"),
            (
                "https://portal.example.org:443",
                "https://portal.example.org",
            ),
            (
                "https://portal.example.org:8443",
                "https://portal.example.org:8443",
            ),
            ("http://localhost:3000", "http://localhost:3000"),
        ] {
            assert_eq!(parse_portal(text).unwrap(), portal);
        }
        for text in [
            "portal.example.org",
            "http://portal.example.org",
            "https://*.example.org",
            "https://a.org/page",
            "https://a.org:x",
            "null",
            "https://user@a.org",
        ] {
            assert!(parse_portal(text).is_err(), "{text}");
        }
    }

    #[test]
    fn websites_of_modules_are_understood() {
        for (text, website) in [
            ("https://Example.org", "https://example.org/"),
            (
                " https://example.org/API/v1 ",
                "https://example.org/API/v1/",
            ),
            ("http://localhost:3000/", "http://localhost:3000/"),
        ] {
            assert_eq!(parse_website(text).unwrap(), website);
        }
        for text in [
            "",
            "example.org/api",
            "http://example.org",
            "https://example.org/a/../b",
            "https://example.org/a?b=c",
            "https://user@example.org/",
        ] {
            assert!(parse_website(text).is_err(), "{text}");
        }
    }

    #[test]
    fn website_is_open_for_the_right_people() {
        let mut settings = Settings::default();
        let person = |admin| Actor {
            user: 1,
            admin,
            roles: Vec::new(),
        };
        let (admin, player) = (person(true), person(false));
        let open = |s: &Settings| {
            [
                s.website_is_open_for(&admin, Origin::LocalNetwork),
                s.website_is_open_for(&player, Origin::LocalNetwork),
                s.website_is_open_for(&player, Origin::Internet),
            ]
        };
        assert_eq!(open(&settings), [true, false, false]);
        settings.website.domain = Some("westmarch.example.org".into());
        assert_eq!(open(&settings), [true, false, false]);
        settings.features.insert(Feature::PlayerWebsite);
        assert_eq!(open(&settings), [true, true, true]);
        settings.website.domain = None;
        assert_eq!(open(&settings), [true, true, false]);
        settings.website.enabled = false;
        assert_eq!(open(&settings), [false, false, false]);
    }

    #[test]
    fn rights_follow_the_chosen_roles() {
        let mut settings = Settings {
            moderator_role: Some(10),
            dm_role: Some(20),
            ..Settings::default()
        };
        let person = |admin, role| Actor {
            user: 1,
            admin,
            roles: vec![role],
        };
        let [admin, moderator, dm] = [person(true, 0), person(false, 10), person(false, 20)];
        let who = |s: &Settings, right| [&admin, &moderator, &dm].map(|a| a.may(s, right));
        assert_eq!(who(&settings, Right::EditRules), [true, true, false]);
        assert_eq!(who(&settings, Right::OfferQuests), [true, true, true]);
        // Chosen roles replace the usual ones, for this right only.
        settings.rights.insert(Right::EditRules, [20].into());
        assert_eq!(who(&settings, Right::EditRules), [true, false, true]);
        assert_eq!(who(&settings, Right::ManageShop), [true, true, false]);
        settings.rights.insert(Right::EditRules, [].into());
        assert_eq!(who(&settings, Right::EditRules), [true, false, false]);
    }

    #[test]
    fn rewards_combine_fixed_hourly_and_difficulty() {
        let mut settings = Settings::default();
        let reward = Reward {
            per_quest: 2,
            per_hour: 3,
        };
        assert_eq!(settings.reward(reward, Difficulty::Normal, 90), 6);
        settings.difficulty_percent.insert(Difficulty::Hard, 150);
        assert_eq!(settings.reward(reward, Difficulty::Hard, 90), 9);
    }

    #[test]
    fn local_times_respect_daylight_saving() {
        let settings = Settings::default();
        let winter = settings.parse_time("2027-01-31 19:30").unwrap();
        let summer = settings.parse_time("31.07.2027 19:30").unwrap();
        assert_eq!(winter % 86_400, 18 * 3600 + 1800);
        assert_eq!(summer % 86_400, 17 * 3600 + 1800);
        assert_eq!(settings.format_time(winter).unwrap(), "31.01.2027 19:30");
        assert!(settings.parse_time("morgen").is_err());
    }
}
