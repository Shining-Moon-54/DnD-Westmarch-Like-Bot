# Roadmap

[Index](README.md) · [Deutsch](../de/roadmap.md)

**Status: 2026-12-26, after 0.1.0-alpha.3.** Implemented are the [core](alpha.md) with CLI, setup website, Discord adapter, vault and declarative module management, and [characters, quests, XP, rules, currencies, shop, trading, campaigns and maps](community.md). The table lists acceptance criteria; what is still missing is listed here.

Still open in the phases already started:

- **2 Storage:** done: local database, [PostgreSQL](community.md#data-on-a-postgresql-server), accounting, export and verified move in both directions.
- **3 Rules/characters:** the private review report lists all stored imported entries with the decisive current list match. Still missing: comparison of a new import with the last approved state, checks of prerequisites and versioned rule IDs in the report, protected review channel.
- **4 Quests/XP:** configurable message texts, individual rewards per player, permanently stored personal boundaries.
- **5 Campaigns/economy:** prices in several currencies, items as quest rewards, amount limits and roles for exchanges and trades, trades with several goods at once, import from files or interfaces, quests with prerequisites from the campaign.
- **6 Maps:** further image formats, tile size as a setting, S3-compatible storage, freely zoomable view (with the web portal).
- **7 Web:** the [website for administrators](community.md#website-for-administrators) in the local network and the [website for players](community.md#website-for-players) with HTTPS, and the [interface for own portals](portal.md) are done. Missing is the freely zoomable map.
- **Modules:** [modules with own code](modules.md) are finished. [Rights](community.md#hand-out-rights) can be handed out to roles one by one. They can also move currencies and items, write publicly, work at fixed times and load from the permitted network destinations.
- **8 Operations:** the [AI](community.md#ai) with questions for everyone and orders for administrators, the [automatic backups](community.md#backup-and-move) and [updates](alpha.md#update) are done. The test mode is a [copy for a test server](community.md#try-things-out-safely). The Foundry copy text is missing.
- **All:** test with a real Discord server.

| Phase | Deliverable / acceptance criteria |
|---|---|
| 0 – Foundations (completed) | Bilingual planning, repository conventions, establish the MIT-derived license with visible attribution; document open assumptions. |
| 1 – Core (alpha started) | Rust workspace, local runtime, first-run config via CLI and temporary LAN administration website, protected credentials, guild selection, permissions, module registry. All optional modules off; resume setup/restart; no duplicated Discord resources. |
| 2 – Storage (done) | Local embedded adapter and PostgreSQL, automatic schemas, transactional accounting, neutral exports and verified bidirectional migration. |
| 3 – Rules/characters (started) | Rule revisions, forum updates, menus, authorized JSON fixture import, complete review post with human decision. No automatic character rejection. |
| 4 – Quests/XP (started) | Applications with optional admin-controlled level validation (minimum/maximum independently switchable), cancellation for violations of active limits, selection, minimum counts, private messages/emoji, content warnings/protected safety boundaries, configurable quest/time/difficulty XP, separate account-wide DM rewards and XP balances, per-level cost table/formula, character panel and player-initiated advancement with manual D&D Beyond reconciliation, accurate reward ledger and retry/error tests. |
| 5 – Campaigns/economy (started) | Changing DMs/players, shared world state; optional currency definitions, account/character wallets, exchanges and item catalog; shop/unlocks/slots, inventory/crafting, separate trading and auction house after secure ledger. |
| 6 – Maps (started) | Pixel-exact lossless reconstruction with overlap, zoom pyramid/streaming, protected layers, Discord navigation. |
| 7 – Web (started) | API contracts, one-time-token login, HTML5 export, functional parity, public rules, hosting profiles and deployment adapters where possible. |
| 8 – Integration/operations (started) | AI adapters (questions for everyone, commands for administrators only, including administrator chat for confirmed catalog/shop imports), Foundry DM copy text and paste form (inspect parser first), plugins, backup/restore, updater, diagnostics, sandbox, DE/EN and CI release matrix. |

## Cross-cutting tests

- Test LAN setup before Discord credentials exist, protected local login, interface binding and shutdown; keep the public portal independent.
- Test quest level limits server-side: both checks off, minimum only, maximum only, both on; unset limits, admin toggling and unauthorized change attempts; below minimum, at minimum, in range, at maximum, above maximum, and a single exact required level. Test character changes, confirmed level changes, quest-bound edits, waiting list, DM selection, direct API requests and minimum count at start; no invalid slot reservations or retrospective historical changes.
- XP changes trigger no advancement check or notification. Read-only progress display, player-requested advancement, manual D&D Beyond level, transactional XP cost and remainder.
- AI: the path for questions cannot change anything, not even for administrators or through cleverly worded texts; commands are administrator-only, including direct API calls; no AI background jobs. Test Foundry import with one complete copyable payload.

- Every use case works without website. Shared business tests for Discord/API. Disabled optional module has no active jobs/routes/commands; data retained.
- First install and upgrades keep optional modules disabled. Setup and partial failures can resume idempotently.
- Secure storage and revocation of secrets, single-use tokens, role changes, private data excluded from public responses/logs.
- Export/migration with counts, checksums, ledger balance and rollback test; no duplicate rewards.
- Test distinct player/DM rewards, account-wide DM XP, wallet scope, level-dependent exchange rules, unlock/slot purchases, shop prices and authorized catalog imports. Test API/file/text import deduplication and provenance; AI drafts may be saved only on active admin confirmation. Prevent duplicate purchases/rewards and spending reserved assets; reject same account IDs in trades and auctions by default; test separate configuration and race conditions.
- Maps: reconstruct original pixels and edge coordinates, measure memory/CPU, protect private layers server-side.
- Native build/smoke tests for Linux x86_64/i686/ARM64/ARMv7 and Windows x86_64/i686/ARM64, macOS where possible. Report tested targets; measure performance rather than guarantee it.
- Bilingual documentation links, API schemas, formatting, dependency/license checks; release checksums and secure update chain.
- Original-project attribution and link are accessible to ordinary users in the Discord main menu and visible footer of the optional web portal, including when all optional modules are disabled.

## Open decisions

- Document license terms and compatibility of selected dependencies; the [project license](../licensing.md) is established.
- Full platform/library compatibility, precise plugin sandbox and measured benchmarks.
- Authorized automated D&D Beyond access and actual SW-Importer parser format based on available files.
- Final API schemas, cross-domain authentication, provider terms and deployment adapters.
- No multi-tenancy or external event interface in version 1.
