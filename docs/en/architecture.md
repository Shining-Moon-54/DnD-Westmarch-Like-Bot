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

A restricted, versioned WebAssembly interface is a plugin candidate. Plugin code must not arbitrarily read files, secrets or network resources. Permissions are granted individually. The final implementation is open.

Network access of running modules (mandatory): only the following destinations are permitted; the core rejects everything else.

| Destination | Permitted |
|---|---|
| D&D Beyond Character Service | only `https://character-service.dndbeyond.com/character/v5/character/*` |
| D&D Beyond | `https://dndbeyond.com`, `https://www.dndbeyond.com` |
| Discord | only through the core, never with direct access to the bot token |
| Own website and own database | only the addresses entered by the operator |

The core performs the requests itself and checks protocol (HTTPS), complete host name and path, again after every redirect. Modules cannot extend the list. Technical permission does not replace the provider's consent, see [Workflows](workflows.md). Current modules (API 1) are pure data and cannot communicate at all. Installation is separate: the operator downloads module packages from GitHub only, or installs them from a local file.

## Modules with own code (plan)

Everybody should be able to add modules with own functions, without building the bot again. The plan is WebAssembly files, which the bot loads at the start and runs in isolation. A module can only do what the core offers and an administrator has allowed; fixed administrator rights are never part of that.

Measured with the same shop page, once built in and once as a module with `wasmtime` 52 (Linux x86_64, not on a Raspberry Pi):

| | Built in | As a module |
|---|---|---|
| 25 offers | 0.012 ms | 0.042 ms |
| 200 offers | 0.057 ms | 0.196 ms |
| Loading at the start | – | 75 ms |
| Memory | – | about 10 MB more |

The interpreter `wasmi` needs less memory, but is about seven times slower than `wasmtime` for the same page (0.31 and 1.55 ms).

## Public data contracts (proposal)

- Stable IDs for users, characters, quests, campaigns, transactions, rules, maps, reviews and external references.
- DTOs with versioned JSON schemas; UTC timestamps displayed in local time.
- Readable documented names. Proposed: `users`, `characters`, `quests`, `quest_participants`, `quest_rewards`, `campaigns`, `currencies`, `wallets`, `reward_policies`, `exchange_rules`, `transactions`, `ledger_entries`, `item_definitions`, `inventory_entries`, `shop_offers`, `character_slot_entitlements`, `trade_offers`, `auction_listings`, `auction_bids`, `escrow_reservations`, `rules`, `reviews`, `maps`, `map_tiles`, `discord_resources`, `audit_logs`, `schema_migrations`.
- Account and character wallets, separate DM XP balance, versioned exchange/price rules, shop purchases, trades and auction reservations use shared transactional accounting and documented owner IDs. No duplicate rewards or double-spending reserved assets. Details: [Economy](economy.md).
- Store XP entries and level-up requests separately; confirmed level, available XP balance, rule revision and any pending level-up request. Only explicit player action starts an eligibility check; progress display is read-only.
- Documentation: OpenAPI, JSON schemas, data dictionary and relationship diagrams; protected database inspector/export for administrators.
- Example API resources: `/api/v1/characters`, `/api/v1/quests`, `/api/v1/campaigns`, `/api/v1/public/rules`, `/api/v1/maps/{id}/tiles`, `/api/v1/auth/token`. Not live endpoints yet.
- Server-side role checks on every action, not merely UI restrictions. Private safety disclosures and secrets are excluded from public APIs, logs and AI context.

## Technical candidates

| Purpose | Candidate |
|---|---|
| Async runtime / Discord | Tokio / Twilight |
| HTTP API / JSON | Axum / Serde |
| PostgreSQL / HTTP client | SQLx / Reqwest |
| Embedded non-SQL database | redb (implemented) |
| Config / logging | TOML / Tracing |
| Web / maps | Vanilla JS / OpenSeadragon |
| Credentials | OS keyring, protected service credentials |

Confirm libraries, license compatibility, ARMv7/x86 support and performance through builds and tests before final selection.

References: [Twilight](https://twilight.rs/), [redb](https://docs.rs/redb/), [Rust target support](https://doc.rust-lang.org/rustc/platform-support.html), [OpenSeadragon](https://openseadragon.github.io/).
