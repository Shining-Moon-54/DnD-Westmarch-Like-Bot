# Roadmap

[Index](README.md) · [Deutsch](../de/roadmap.md)

**Status: planning (2026-12-18).** None of the software features below should be understood as implemented or tested.

| Phase | Deliverable / acceptance criteria |
|---|---|
| 0 – Foundations (current) | Bilingual planning, repository conventions, establish the MIT-derived license with visible attribution; document open assumptions. |
| 1 – Core | Rust workspace, local runtime, first-run config, protected credentials, guild selection, permissions, module registry. All optional modules off; resume setup/restart; no duplicated Discord resources. |
| 2 – Storage | Local embedded adapter and PostgreSQL, automatic schemas, transactional accounting, neutral exports and verified bidirectional migration. |
| 3 – Rules/characters | Rule revisions, forum updates, menus, authorized JSON fixture import, complete review post with human decision. No automatic character rejection. |
| 4 – Quests/XP | Applications, selection, minimum counts, private messages/emoji, content warnings/protected safety boundaries, accurate reward ledger and retry/error tests. |
| 5 – Campaigns/inventory | Changing DMs/players, shared world state, optional crafting/currency functions. |
| 6 – Maps | Pixel-exact lossless reconstruction with overlap, zoom pyramid/streaming, protected layers, Discord navigation. |
| 7 – Web | API contracts, one-time-token login, HTML5 export, functional parity, public rules, hosting profiles and deployment adapters where possible. |
| 8 – Integration/operations | AI adapters, Foundry export (inspect parser first), plugins, backup/restore, updater, diagnostics, sandbox, DE/EN and CI release matrix. |

## Cross-cutting tests

- Every use case works without website. Shared business tests for Discord/API. Disabled optional module has no active jobs/routes/commands; data retained.
- First install and upgrades keep optional modules disabled. Setup and partial failures can resume idempotently.
- Secure storage and revocation of secrets, single-use tokens, role changes, private data excluded from public responses/logs.
- Export/migration with counts, checksums, ledger balance and rollback test; no duplicate rewards.
- Maps: reconstruct original pixels and edge coordinates, measure memory/CPU, protect private layers server-side.
- Native build/smoke tests for Linux x86_64/i686/ARM64/ARMv7 and Windows x86_64/i686/ARM64, macOS where possible. Report tested targets; measure performance rather than guarantee it.
- Bilingual documentation links, API schemas, formatting, dependency/license checks; release checksums and secure update chain.
- Original-project attribution and link are accessible to ordinary users in the Discord main menu and visible footer of the optional web portal, including when all optional modules are disabled.

## Open decisions

- Legal review of the [project license](../licensing.md) and dependency license compatibility before the first software release.
- Full platform/library compatibility, precise plugin sandbox and measured benchmarks.
- Authorized automated D&D Beyond access and actual SW-Importer parser format based on available files.
- Final API schemas, cross-domain authentication, provider terms and deployment adapters.
- No multi-tenancy or external event interface in version 1.
