# Architecture

[Index](README.md) · [Deutsch](../de/architektur.md)

## One core, separate interfaces

```mermaid
flowchart TD
  D[Discord Gateway / REST] --> C[Application Core]
  W[Optional HTML5 portal] --> A[Optional HTTP REST API]
  A --> C
  SUI[Local setup web server] --> C
  C --> M[Active modules and permissions]
  M --> S[Storage abstraction]
  S --> L[Local embedded database]
  S --> P[PostgreSQL]
  M --> B[Media storage: local / S3]
  M --> I[Optional AI adapters]
```

The Discord adapter can execute internal use cases directly in the same process. The optional web portal uses HTTPS and JSON; bot tokens and database credentials are never delivered to the public frontend. The local setup web server is a separate temporary core endpoint with independent first-run authentication and protected credential input, independent of the optional web portal or Discord login. It can be shut down separately. Separate backend deployments use authenticated service connections. A canonical business layer decides permissions, validation and accounting.

Example: Discord `/quest complete` and the corresponding web action call the same use case. Completing a quest transactionally records rewards and pending internal synchronization tasks. Retried requests must not pay twice. Forum posts and notifications are reliably updated afterwards.

## Proposed repository layout

```text
apps/westmarch/       Command entry point and composition
crates/core/          Domain, use cases and module manager
crates/discord/       Gateway, REST, interactions and resources
crates/api/           REST/OpenAPI and authentication
crates/setup/         Local setup server and CLI
crates/storage/       Shared contract and local/Postgres adapters
crates/media/         File formats and media storage
crates/plugins/       Extension interface
modules/              Independent business modules
web/                  Deployable static HTML5 files
config/               Public example configuration
migrations/           Versioned adapter schemas
locales/              de and en
docs/                 Bilingual Markdown documentation
tests/                Integration, contract and platform tests
```

The executable alpha Cargo workspace initially includes `apps/westmarch` and `crates/core`; the remaining directories describe the intended layout. See [Alpha](alpha.md). Each module documents its purpose, configuration, permissions, dependencies, API and tests in a README.

## Interfaces and module lifecycle

Modules describe capabilities, commands, web menu items, permissions, schema versions and dependencies. Activation: preview, check permissions, explicit dependency approval, migrate and register. Deactivation: stop jobs, unregister commands/API routes and retain data. No hidden automatic activation. Distinguish required and optional dependencies.

Modules with own code run isolated as WebAssembly and can read neither files nor secrets nor the network; see [below](#modules-with-own-code).

Network access of running modules (mandatory): only the following destinations are permitted; the core rejects everything else.

| Destination | Permitted |
|---|---|
| D&D Beyond Character Service | only `https://character-service.dndbeyond.com/character/v5/character/*` |
| D&D Beyond | `https://dndbeyond.com`, `https://www.dndbeyond.com` |
| Discord | only through the core, never with direct access to the bot token |
| Own website and own database | only the addresses entered by the operator |

The bot performs the requests itself (`discord/module_work.rs`) and checks protocol (HTTPS; without encryption only on the same computer), complete host name and path, again after every redirect. Modules cannot extend the list. Technical permission does not replace the provider's consent, see [Workflows](workflows.md). Modules with own code need a [permission](modules.md#loading-from-the-internet) for it, and reach D&D Beyond only through a click and only for reading. Panels are pure data. Installation is separate: the operator downloads module packages from GitHub only, or installs them from a local file; administrators can also give loading from GitHub as an [order to the AI](community.md#ai).

The bot itself also contacts [Let's Encrypt](community.md#website-for-players), but only if an administrator has entered a domain for the website. It asks GitHub only for `westmarch update`, or once a day for new versions if hints about them are switched on.

It contacts the [AI provider](community.md#ai) only if the operator has configured one and a person asks something (`apps/westmarch/src/ai.rs`), without redirects and outside the own network only with HTTPS. Modules cannot reach the AI. Questions and orders are separate paths in the code (`crates/core/src/ai.rs`): the answer to a question never becomes a command, and commands come from a fixed list and are confirmed by an administrator.

## Modules with own code

Everybody can [build](modules.md) and add modules with own functions, without building the bot again. A module is a WebAssembly file, which the bot translates at the start and runs in isolation with `wasmtime` (`crates/core/src/programs.rs`). It can only do what the core offers and an administrator has allowed when enabling it; fixed administrator rights are never part of that.

- The bot checks the checksum of the file before every start. Each request begins with fresh memory and has limits for instructions, time and memory.
- Changes are collected and saved in one transaction at the end. Requests to the same module run one after the other, so that no change gets lost.
- The interface has its own version number (`core_api = 2`), so that panels (`core_api = 1`) stay valid.

Measured with `wasmtime` 52 on Linux x86_64, not on a Raspberry Pi: a page of the example module with 20 notes takes 0.12 ms, translating at the start 180 ms, plus about 12 MB of memory. The program grows from 15.6 to 24.3 MB. For comparison, the same shop page with 25 offers: built in 0.012 ms, as a module 0.042 ms.

The interpreter `wasmi` needs less memory, but is about seven times slower than `wasmtime` for the same page (0.31 and 1.55 ms).

## Public data contracts (proposal)

- Stable IDs for users, characters, quests, campaigns, transactions, rules, maps, reviews and external references.
- DTOs with versioned JSON schemas; UTC timestamps displayed in local time.
- Readable documented names. Proposed: `users`, `characters`, `quests`, `quest_participants`, `quest_rewards`, `campaigns`, `currencies`, `wallets`, `reward_policies`, `exchange_rules`, `transactions`, `ledger_entries`, `item_definitions`, `inventory_entries`, `shop_offers`, `character_slot_entitlements`, `trade_offers`, `auction_listings`, `auction_bids`, `escrow_reservations`, `rules`, `reviews`, `maps`, `map_tiles`, `discord_resources`, `audit_logs`, `schema_migrations`.
- Account and character wallets, separate DM XP balance, versioned exchange/price rules, shop purchases, trades and auction reservations use shared transactional accounting and documented owner IDs. No duplicate rewards or double-spending reserved assets. Details: [Economy](economy.md).
- Store XP entries and level-up requests separately; confirmed level, available XP balance, rule revision and any pending level-up request. Only explicit player action starts an eligibility check; progress display is read-only.
- Documentation: OpenAPI, JSON schemas, data dictionary and relationship diagrams; protected database inspector/export for administrators.
- Interface for own portals: see [Build your own portal](portal.md). More data is planned, for example campaigns and maps.
- Server-side role checks on every action, not merely UI restrictions. Private safety disclosures and secrets are excluded from public APIs, logs and AI context.

## Technical candidates

| Purpose | Candidate |
|---|---|
| Async runtime / Discord | Tokio / Twilight |
| HTTP API / JSON | Axum / Serde |
| PostgreSQL / HTTP client | postgres with rustls / Reqwest |
| Embedded non-SQL database | redb (implemented) |
| Config / logging | TOML / Tracing |
| Web / maps | Vanilla JS / OpenSeadragon |
| Credentials | OS keyring, protected service credentials |

Confirm libraries, license compatibility, ARMv7/x86 support and performance through builds and tests before final selection.

References: [Twilight](https://twilight.rs/), [redb](https://docs.rs/redb/), [Rust target support](https://doc.rust-lang.org/rustc/platform-support.html), [OpenSeadragon](https://openseadragon.github.io/).
