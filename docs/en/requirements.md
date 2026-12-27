# Requirements

[Index](README.md) · [Deutsch](../de/anforderungen.md)

## Mandatory principles

- Rust implementation. Native releases for Linux and Windows on x86, x86_64 and ARM64; ARMv7 and additional platforms including macOS subject to compatibility testing. Low resource usage and reliable continuous operation, including on a Raspberry Pi.
- Self-hosted: initially one bot instance manages exactly one Discord server with its own Discord application. No mandatory central cloud.
- Built in and always on are characters, character import including D&D Beyond, rules and quests, and the administration website (in the local network, can be switched off). Everything else is optional and can be chosen during setup. Everybody should be able to add own modules with own code.
- Administrators decide who may do what. Fixed administrator rights, above all handing out permissions, cannot be passed on, neither to moderators nor to modules or the AI.
- All optional modules start disabled. Activation and configuration take place in the bot administration; modules added by updates also remain disabled. Only core functions are mandatory.
- **Functional parity:** Discord and the optional web portal expose the same business functions and administration features. No function requires the portal. Presentation may differ due to platform constraints.
- Temporary local administration website as part of core setup when a suitable private network is detected; CLI/loopback alternative. Can be shut down independently of the optional web portal after setup.
- Bundled portal uses static HTML5, CSS and JavaScript. Custom frontends may use any technology and the documented API; hosting and automated deployments are optional.
- Visible attribution and link to the [original project](https://github.com/Shining-Moon-54/DnD-Westmarch-Like-Bot) under the [license](../licensing.md) are part of the core Discord menu and optional web frontend, not a disableable module; branding is customizable.
- German and English user interfaces and human-readable Markdown documentation. Readable English source code with modular directories.
- Multi-tenancy is outside initial scope. No separate external event/integration interface; internal events for reliable synchronization are permitted.

## Modules

| Module | Requirements |
|---|---|
| Core | Configuration, storage abstraction, identity/permissions, Discord adapter, module and plugin management, schema migrations, secure error logging |
| Characters | Multiple characters per user; interactive overview with confirmed level, XP progress towards next level, currencies, status, classes, character data, inventory and sheet link; player-initiated level-up only |
| D&D Beyond | Import and update user-provided JSON; persist source identity; automated retrieval only if authorized |
| Review | Check rules, 2014/2024, homebrew, classes, species, feats, spells, items and prerequisites; provide a complete report for human review |
| XP/economy | D&D Beyond uses milestone; bot tracks XP per character. Quest-, time- or combined rewards, difficulty settings, per-level costs or scaling formula; eligibility check only on player request, manual D&D Beyond level-up; fully configurable currencies with account/character scope, separate player/DM rewards and account-wide DM XP pool, transactional history |
| Quests | Interactive applications, character selection, date/time/duration, optional inclusive minimum/maximum level checks independently configurable by administrators (enabled limits are mandatory), minimum/maximum, DM selection, waiting list, private messages, completion and archive |
| Campaigns | Server-wide branching stories with changing players, characters and DMs; shared consequences, NPCs, factions and timeline |
| Rules | One versioned rulebook: interactive Discord menu, automatically maintained forum, public optional website; link structured validation policies |
| World maps | Lossless original-resolution tiles, exact pixel coordinates, overlap, zoom levels, markers, public/protected layers |
| Inventory/crafting | Item catalog, inventory, crafting and downtime; imported, custom and permitted homebrew items; API/file/text import and optional AI import wizard |
| Economy and shop | Fully configurable currencies, DM-only currencies, exchange rates including confirmed character-level dependent rates, goods, unlocks, character slots and configurable prices |
| Trading | Independently enabled direct player trading; same-owner character trades prohibited by default, separately configurable |
| Auction house | Independently enabled listings, bidding/buyout, expiry, fees, escrow reservations and audited settlement; same-owner transactions prohibited by default |
| Web | Static HTML5 files, bot-issued login token, REST/OpenAPI, choice of host or custom website |
| AI | Optional; everyone may ask, only administrators give commands, on [separate paths inside the bot](operations.md#ai); no automatic calls; admin chat for requested shop/catalog drafts with explicit confirmation; operator-provided keys, provider/protocol adapters, local models, cost controls |
| Operations | Optional backup, updates, diagnostics, test mode, localization and plugins |

## Automatic decisions

Structurally invalid quest listings are automatically rejected; an underfilled quest must not start. Applications outside enabled and configured level limits are ineligible; use the confirmed character level. Administrators can independently disable minimum and maximum enforcement; if both are disabled, there is no level restriction. However, characters that violate rules are **never automatically rejected**: an administrator or moderator makes the decision using the full review report. AI is never invoked automatically and does not make approval, reward or administrative decisions. XP awards do not trigger automatic level-up checks or notifications.

[Quest workflows and integrations](workflows.md) · [Economy, shop and auction house](economy.md)
