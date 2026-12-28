# Storage, security and operations

[Index](README.md) · [Deutsch](../de/betrieb.md)

## Storage adapters and automatic initialization

A shared storage contract abstracts the database. Local: embedded transactional non-SQL storage (redb is a candidate). External: PostgreSQL, including compatible services. First run initializes core structures; enabling modules migrates their schemas. Document schema versions and indexes. PostgreSQL setup requires credentials with relevant DDL permissions; an ordinary public REST key is insufficient. Use restricted operational credentials after setup.

### Moving storage

A versioned neutral export (JSON/JSONL and checksummed manifest) connects adapters in both directions. Planned flow: preview, consistent backup, pause writes, initialize destination, transfer records with IDs, relationships and history, verify counts/checksums/integrity rules, then switch to target atomically. Keep source; roll back on failure. No silent loss. Migration covers only our own data model; never arbitrarily overwrite external databases. Transfer or reference media separately. Do not export plaintext secrets.

## Credentials and authentication

- Store/process tokens, database passwords, AI keys and hosting credentials server-side only; local setup input requires an authenticated protected connection, never deliver them to the public portal. Protected OS keyring or service credentials (Windows Credential Manager, Linux Secret Service/systemd, macOS Keychain, or encrypted storage with a separately held key).
- Strict file permissions, no plaintext secrets in logs/Git/site, secure atomic writes; don't place an unprotected encryption key next to encrypted data. Re-enter credentials if keys are lost. Regularly verify/revoke access.
- Optional web login: bot issues a cryptographically random, short-lived, single-use code shown privately. Backend stores hash, checks expiry/user/guild/roles and consumes the code atomically; rate limits failed attempts, issues revocable session.
- HTTPS, protected session cookies or secure session mechanism selected after cross-origin/browser tests, CSRF/XSS protection, origin allowlist. CORS is not authorization. New sessions and sensitive actions require current guild access. No bot token in browser. Public rulebook requires no login.
- Personal safety boundaries are separately access-controlled and encrypted where available, shared with responsible DMs only with permission and legitimate access. No general logs, public posts, Foundry exports or AI transmission. Provide review and deletion controls.

## World maps and media

Keep the original image unchanged. Example: 20,000 × 12,000 px, core tiles 2,048 × 2,048 px, overlapping edges (configurable, target 2–4k pixels). Top-left origin, zero-based original pixels, half-open bounds. For 64 px shared overlap (32 px padding per edge): tile 0 core x=[0,2048), file x=[0,2080); tile 1 core x=[2048,4096), file x=[2016,4128). Both contain identical pixels 2016 through 2079. Clip edges and never blend duplicate pixels when reconstructing. Per tile: map ID, level, row/column, core/file bounds in original coordinates, dimensions, path and checksum. Pin/hex coordinates remain unchanged.

Lossless original-resolution tiles (PNG or appropriate lossless WebP), preserve alpha and relevant color metadata; compare reconstructed pixels with original. Lower zoom levels are derived views, not replacements for the original. Load visible tiles only, cache and bound concurrent decoding; process large maps incrementally/streaming, rather than loading unchecked entire rasters into memory. Discord shows crops and zoom navigation, web provides freely zoomable maps. Protect DM-only layers, fog of war, hidden pins/tiles at the server; do not deliver private content to players.

Files are stored locally or in S3-compatible media storage; DB holds metadata and access rights. Public assets may be served publicly, private assets require authorized retrieval. Keep optimized previews separate.

## AI

**Partly implemented:** [how to use it](community.md#ai). Still missing are editing single proposals before accepting them, allowed sources outside the bot and showing the tokens used.

AI permissions (decision of the project owner, 2026-12-27): there are two separate paths inside the bot. The bot recognizes by the Discord ID who is writing and checks their current rights; Discord channels do not matter for this. **Asking** is allowed for everyone; this path contains no function that changes anything. **Commands**, such as installing a module, work only in the admin path. Only administrators can adjust this.

Profiles define base URL, model, protected key and supported capabilities. Common interface for OpenAI-compatible Chat Completions/Responses, native Anthropic Messages and Gemini, local Ollama/LM Studio/llama.cpp, gateways such as OpenRouter; test protocol support. Only administrators may configure AI. Every call requires an explicit action of a person and a server-side check of their rights. No background, automatic moderation, scheduled or event-triggered AI calls. Deterministic rule checks remain independent of AI. Allowed sources, token/cost limits, timeout/cancellation, no unsolicited provider fallback. AI assists with drafts, lore, reports, rulebook questions and, on explicit administrator request, a protected [shop/catalog import chat](economy.md#ai-assisted-import-wizard). AI outputs are drafts explicitly confirmed by the administrator for normal validated storage. No access to secrets or personal boundaries; no autonomous administrative changes or rewards.

## Maintenance modules

| Module | Behavior |
|---|---|
| Backup ([done](community.md#backup-and-move)) | Scheduled/manual; consistent DB/media, protected/encrypted backups, documented restore and verification |
| Updater ([done](alpha.md#update), on command of the operator) | Check releases, verify checksums/authenticity, preview, backup, migrate and roll back; new modules remain disabled |
| Diagnostics | Redacted logs, Gateway/API/DB health, resources and actionable error guidance |
| Test mode ([done](community.md#try-things-out-safely)) | Isolated test data and optional separate Discord guild; no live payouts, live messages or production changes |
| Localization | DE/EN, per-server and potentially per-user language, stable translation keys |

All are optional and initially off. Security-critical core logs, safe schema migrations and controlled error handling remain active.

References: [OWASP Cryptographic Storage](https://cheatsheetseries.owasp.org/cheatsheets/Cryptographic_Storage_Cheat_Sheet.html), [OWASP Session Management](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html), [OpenSeadragon custom tile sources](https://openseadragon.github.io/examples/tilesource-custom/).
