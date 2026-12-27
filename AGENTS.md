# Notes for AI assistants and new contributors

Read this before changing code. It lists what is easy to break and hard to see.

## Map

| Path | Responsibility |
|---|---|
| `crates/core` | All rules: configuration, setup steps, vault, module registry, community data. Knows nothing about Discord or HTTP. |
| `crates/core/src/guild.rs` | Shared by all community topics: `Guild` (entry point), `Actor`, refusals, XP history, queued messages. |
| `crates/core/src/{characters,quests,rules,campaigns,settings,beyond}.rs` | One topic each: types plus use cases. |
| `crates/core/src/briefing.rs` | Character links for the DM before a session, with the check of level and blocked contents. |
| `crates/core/src/economy.rs`, `shop.rs` | Currencies, balances and exchange; items, offers and purchases. |
| `crates/core/src/{trade,auctions,crafting}.rs` | Deals between players and recipes. Goods set aside live in the record of the deal. |
| `crates/core/src/maps.rs`, `tiles.rs` | Maps: who sees what, pins, fog, drawing a section; tiles and zoom levels on disk. |
| `crates/core/src/store.rs` | Embedded database, export and import. |
| `crates/core/src/programs.rs` | Runs modules with own code (WebAssembly) in isolation. |
| `apps/westmarch/src/main.rs` | Entry point; lists what each other module does. |
| `apps/westmarch/src/discord/mod.rs` | Connection, event loop, sending answers. |
| `apps/westmarch/src/discord/panel.rs` | Entry point for requests, main menu, modules. No network access. |
| `apps/westmarch/src/discord/{characters,quests,rules,economy,shop,trade,auctions,crafting,campaigns,maps,admin}.rs` | Pages of one topic. `ui.rs` has the building blocks. |
| `apps/westmarch/src/discord/delivery.rs` | Sends queued messages and posts, processes deadlines. |
| `apps/westmarch/src/discord/beyond.rs` | Loads characters from D&D Beyond or an uploaded file. |
| `apps/westmarch/src/download.rs` | The only code that fetches files from the internet. |
| `apps/westmarch/src/lan.rs` | Access from the home network: private address, certificate in memory, redirect from HTTP to HTTPS on one port. |
| `apps/westmarch/src/setup_web.rs` | Temporary setup website. |
| `apps/westmarch/src/web/` | Website for administrators: `mod.rs` opens it and guards requests, `login.rs` codes and sessions, `api.rs` requests, `app.js` draws Discord's components. |
| `apps/westmarch/src/discord/members.rs` | Asks Discord who somebody is and what they may do; needed by the website. |
| `apps/westmarch/src/discord/programs.rs` | Pages of modules with own code, and enabling modules. |
| `modules/` | Own workspace for WebAssembly: `sdk` for authors, `examples`, finished `packages`. |
| `scripts/` | Packaging, release checks and the browser test. |
| `docs/de`, `docs/en` | Mostly plans. Only `alpha.md`, `gemeinschaft.md`/`community.md` and `module.md`/`modules.md` describe what exists today. |

## Working style

- Code must be easy to read for humans: small functions, clear English names, one topic per file.
- Comments explain *why*. `NOTE:` marks a trap or a decision; read it before editing the lines below it, and add one when you find a new trap.
- Stay with Rust. Prefer the standard library or an existing dependency over a new one.
- Documentation exists in German and English. Change both, and add an entry to `CHANGELOG.md`.
- The project owner speaks German. User-visible texts need German and English (`Language::text`).

## Rules that must not be broken

1. **Secrets:** never print, log or commit tokens or passphrases. Replace errors from Discord and from configuration parsers with own texts, because they can quote secrets.
2. **Setup order:** vault, then runtime file, then clear the plaintext token (`core/src/setup.rs`). Never overwrite a valid file.
3. **File formats:** `credentials.toml`, `runtime.toml`, `modules.json`, `westmarch.redb`, the folder `maps`, exports and module packages are in use. New database fields need `#[serde(default)]`; `KIND` names never change. Changing other fields, key derivation costs or `MODULE_API`/`PROGRAM_API` needs a new version and a migration.
4. **Modules** start disabled and are installed locally, never from Discord. Always check the SHA-256 value first, also before running. Own code of modules runs only in `programs.rs`; its only way out is `Call::answer`, which checks the permission. Administrators see all permissions before they enable a module, and an update disables it again. Never remove a call or change its meaning: modules of others depend on it (`PROGRAM_API`).
   After changing `modules/`, build the example again and update `modules/packages/*.wasm` with its checksum.
5. **Network access of modules:** only the destinations in the table of `docs/en/architecture.md` ("Network access of running modules"). The core makes the request; a module never gets a free network connection. Package downloads come from GitHub only (`module_cli.rs`).
6. **Permissions** are checked on every action, not only when a button is shown.
7. **Setup website:** keep the exact Host/Origin checks, and never listen on all interfaces. Plain HTTP on the HTTPS port only gets a redirect to our own address, never to the Host header, and never reaches the website. `Referrer-Policy: no-referrer` breaks the form; HTTP/2 has no Host header.
   The website for administrators has the same rules. It uses plain HTTP in the local network, so it must never show secrets or be opened to the internet. Every request except signing in starts with `Website::visitor`. Values from the browser can be made up, also those that Discord would refuse; pages must check every value.
8. **Community data:** decide everything in the core, inside one `Database::write`, so that checks and changes cannot be separated. XP change only through `book`; currencies, items and slots only through `economy::move_goods`, which saves the owner itself. Whoever pays confirms a `Quote`; keep that comparison, it stops double payments. Every way to end a trade or an auction must return or hand over the goods and delete the record in the same transaction, also when the feature is switched off. Queue messages with `notify`/`enqueue` in the same transaction; never send from a use case.
9. **Game rules of the owner:** characters, quests and rules are always on; all other features start switched off (ask with `Settings::has`). The website for administrators is the only exception. Characters are never rejected automatically. Earning XP triggers neither a level-up check nor a message. Personal notes, protected warnings and campaign entries that are not public never appear in public posts, logs or archives.
   Hidden map layers, pins and places in the fog are removed in `Guild::map_view`, before the picture leaves the core. Never send them and rely on the other side to hide them.
10. **D&D Beyond:** contact it only for an explicit request of a player, when a moderator approves a character (compares it with what was submitted), or once before a session (`core/src/briefing.rs`). The owner approved this for the private project; commercial use must be clarified first.
11. **Permissions of administrators:** handing out permissions stays with administrators. Neither moderators nor modules or an AI may get around that. `settings::Right` lists what administrators can hand out; ask `Actor::may` or `require_right`, not `is_moderator`. Never add a right for settings, currencies, modules, the website or the rights themselves.
12. **Attribution:** the license requires the visible link to the original project (`ORIGINAL`) in every user interface.

## Performance

The owner weighs improvements like this: response time 1.3, CPU load 1.0, memory 0.6.

- The whole program runs on one thread, which is the fastest variant for this workload. Anything slow or blocking (`ModuleStore`, `Guild`, `persist`, `Vault`) must go through `tokio::task::spawn_blocking`, or it stops the bot. Only `ModuleStore::cached`, `Guild::settings` and `Guild::has_inbox` are safe to call directly. `Panel::uses_disk` decides which requests move to another thread.
- Read modules through `snapshot` or `cached`. They reuse the copy in memory until the file changes.
- Discord expects an answer within three seconds.
- The bot requests no gateway intents, which keeps traffic and memory low. Add one only for a feature that needs it.
- Keep a single TLS stack; check `cargo tree -d` after adding a dependency.
- Measure before optimizing, and write the numbers into the pull request.

## Checks

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo audit
python -m unittest discover -s scripts -p "test_*.py"
(cd modules && cargo clippy --locked --release --target wasm32-unknown-unknown -- -D warnings)
node scripts/browser_test.js target/debug/westmarch   # needs playwright-core and Chrome
```

`apps/westmarch/src/discord/tests.rs` runs the real event loop against a local imitation of Discord. It proves our logic, not Discord's current behavior: say so if a change was not tested with a real bot.

Never weaken or skip a test to make it pass. A security advisory is fixed by updating, not by ignoring it without a written reason.

## Release

Steps are at the top of `.github/workflows/release.yml`. The version is maintained only in `Cargo.toml`. Only the project owner decides about a release.
