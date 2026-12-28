# Guide for AI assistants and new contributors

Read this before you answer questions about this project or change its code. The file is written so that ChatGPT, Claude or any other assistant understands it without further knowledge, even if only this text was pasted into a chat.

**If you see only this file:** you know the goals, decisions, rules and structure, but not the code. Do not invent the contents of files. Ask for the ones you need; the [map](#map) tells you which. The repository is <https://github.com/Shining-Moon-54/DnD-Westmarch-Like-Bot>.

Contents: [What the bot is](#what-the-bot-is) · [How the goals changed and what was done](#how-the-goals-changed-and-what-was-done) · [Decisions of the owner](#decisions-of-the-owner) · [Current state](#current-state) · [Map](#map) · [Working style](#working-style) · [Rules that must not be broken](#rules-that-must-not-be-broken) · [Performance](#performance) · [Checks](#checks) · [Release](#release)

## What the bot is

A Discord bot for Dungeons & Dragons communities that play in the "West Marches" style: many players and several game masters (DMs) share one world, and a new group forms for every quest. The bot takes over the organization: characters, applications for quests, rewards, rules, and optionally money, items, campaigns and maps.

- **Self-hosted:** one program file, written in Rust, for Linux and Windows. It should run well on a small computer such as a Raspberry Pi. One instance serves one Discord server; there is no central cloud.
- **Two ways to use it:** Discord (`/westmarch` opens the main menu with buttons, menus and forms) and a website that shows the same pages. Every function must work without the website.
- **For whom:** the owner's own community, and others who host the bot themselves. Setup, safe defaults and guides must work without knowledge of the owner's computer or server.
- **License:** derived from MIT, with a visible link to the original project. Unofficial; not affiliated with Discord or Wizards of the Coast.

Words used here: *administrator* = has the Discord permission "Administrator"; *moderator* and *DM* = roles chosen in the settings; *XP* = experience points; *feature* = part of the bot that can be switched on and off; *module* = additional file that extends the bot; *core* = `crates/core`, where all rules are decided.

## How the goals changed and what was done

Older texts and older chats may still describe the first plan. The right column counts.

| Topic | First plan (18 December 2026) | Goal now (since 25 to 27 December 2026) |
|---|---|---|
| Structure | A technical core; everything for the community is an optional module and off. | Characters, import (also from D&D Beyond), rules, quests and the website for administrators are built in and on. Everything else ships with the program and is off until chosen. |
| Modules of others | Only panels: pages with fixed texts. Real plugins only in the last phase. | **Main goal:** everybody can build modules with own functions, pages and data. |
| Website | One optional portal, which operators host themselves. | Two websites from the bot itself: for administrators in the local network, for players on the internet if wanted. In addition an interface for portals of others. |
| D&D Beyond | Upload a file; loading by link only after clarification. | Loading by link is approved for this private project, at the few moments listed in rule 10. |
| Permissions | Administrator, moderator and DM with fixed rights. | Administrators hand out single rights to roles; some rights always stay with them. |
| AI | For administrators only, in chosen Discord channels. | Everybody may ask, only administrators give commands, on two paths inside the bot instead of channels. |
| Setup | On the same computer; passphrase with at least 12 characters. | Also from the home network with `--lan`; at least 6 characters, because simple use matters more here. |
| Users | The community of the owner. | Also others who host the bot themselves. |

What was done, in this order:

1. **18 to 21 December:** plan, license, first core with setup, encrypted bot token and panels (0.1.0-alpha.1).
2. **25 December:** review of the whole project. Setup website repaired, Discord library changed from serenity to twilight because of security advisories, answers made faster with less CPU load, more automatic checks.
3. **26 December:** database, characters, quests, XP and rules (0.1.0-alpha.2); currencies, shop, inventory and campaigns (0.1.0-alpha.3).
4. **27 December, not yet released:** trading, auction house, crafting and maps; a second review with its fixes; the check of characters before a session; setup from the home network; the website for administrators; modules with own code; rights for roles; the website for players and the interface for portals of others; modules that move money, write publicly, work at fixed times and load data; PostgreSQL as an alternative to the local file; the AI with its two paths; automatic backups; updates on command; a copy for a test server.

Still open: a test with a real Discord server, and the gaps in the roadmap. Details are under [Current state](#current-state).

## Decisions of the owner

The owner is called **Silbermoon**. Use only this name, everywhere. These decisions are final unless Silbermoon changes them. Do not "fix" them, and ask before you deviate.

**Structure**

- Keep the core slim. Built in and always on are only characters, character import including D&D Beyond, rules and quests. The website for administrators is built in as well and on from the start, but can be switched off.
- Everything else (currencies, shop, trading, auction house, crafting, campaigns, maps, the website for players, AI, automatic backups, hints about new versions) ships with the program, can be switched off, and is **off by default**. It is chosen during setup or later in the settings. An update must not take away what somebody already uses.
- **Main goal:** everybody can add own modules with own functions, with as many possibilities as is safe. Prefer extending the module interface over closing it.

**Website**

- The website for administrators is reachable in the local network only.
- The website for players is off by default, but must be easy to switch on. The bot itself then puts it on the internet, with HTTPS.
- An additional interface (API) lets others build and host their own portals.

**Permissions**

- Administrators decide who may do what, by giving rights to Discord roles.
- Some rights are fixed to administrators and can never be passed on, above all handing out rights. This applies to moderators, modules and AI alike.

**AI**

- Two separate paths inside the bot. They are not two Discord channels: the bot recognizes by the Discord ID who is writing.
- *Asking* is allowed for everyone. This path contains no function that changes anything.
- *Commands*, for example installing a module, work only in the path for administrators. Only administrators can adjust who may do what.
- No AI calls in the background: each one needs an explicit action of a person.

**Characters and quests**

- If a quest has too few chosen players at its start, for example because the DM chose nobody, it is cancelled. This is intended.
- A character can retire only when nothing is open: no running quest, auction, highest bid, trade offer or crafting. There are no automatic refunds.
- Approving a character never fails because of its contents. The private report lists all stored imported entries, including allowed and unknown features, with the decisive current list match. This does not validate prerequisites or link versioned rule IDs. On approval the bot compares it with what was submitted and mentions differences; the moderator may approve anyway.
- Before a session (one hour before the start, at the latest when the quest is started) the DM gets the links to the characters. The bot checks level and blocked contents in the background. Only a problem is mentioned, to the DM and the moderators. The quest is never stopped by it.
- Players start level-ups themselves and change the level on D&D Beyond themselves.

**Setup and security**

- Keep it simple. This is a hobby project without a need for high security; the passphrase needs at least 6 characters on purpose.
- `westmarch setup-web` is reachable only from the same computer. With `--lan` it is reachable in the home network, encrypted with a certificate that exists only for this setup and is never saved. The one-time code, the limit of 15 minutes and the refusal of public addresses must stay.
- If the port is taken, the bot uses an easy one: 4040, 5050, 6060, 7070, 8080 or 9090.
- Modules may reach only the D&D Beyond addresses, Discord (through the core) and the website and database of the operator. Installing modules from GitHub stays possible.

## Current state

As of 2026-12-27. The latest release is 0.1.0-alpha.3; `CHANGELOG.md` lists under "Unreleased" what has been added since. If this section and the code differ, the code is right: please correct this section.

| Part | State |
|---|---|
| Characters, import, XP, quests, rules, check before a session | done |
| Currencies, shop, inventory, campaigns | done |
| Trading, auction house, crafting, maps | done, not yet released |
| Setup in the home network (`--lan`), website for administrators | done, not yet released |
| Modules with own code (WebAssembly), ten rights for roles | done, not yet released |
| Modules move currencies and items, write publicly, work at fixed times, load from permitted addresses | done, not yet released |
| Website for players, with HTTPS on the internet | done, not yet released |
| Interface for portals of others (`docs/en/portal.md`) | done, not yet released |
| PostgreSQL instead of the local file, chosen by the operator | done, not yet released |
| AI: questions for everyone, orders for administrators | done, not yet released |
| Automatic backups, and going back to one | done, not yet released |
| `westmarch update` on command of the operator, hints about new versions | done, not yet released |
| Copy for a test server (`westmarch test-copy`) | done, not yet released |
| Copy text for Foundry | next, needs an example of the format |

**Not yet proven:** everything was tested only with a local imitation of Discord and D&D Beyond, not with a real Discord server. The certificate for the website was tested with the test server of Let's Encrypt, not with the real one. The AI was tested only with an imitation of a provider. Say so whenever it matters.

The order of the work and the remaining gaps are in `docs/en/roadmap.md`. Plans describe intentions; never present them as existing functions.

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
| `crates/core/src/ai.rs`, `ai/commands.rs` | AI: what it gets to read, daily limits; the list of commands it can propose. |
| `crates/core/src/backups.rs`, `discord/backups.rs` | Backups in a folder, when they happen, going back to one; page for administrators. |
| `crates/core/src/test_mode.rs` | Copy of an instance for a test server, without any way to the real one. |
| `crates/core/src/summary.rs` | Community data as JSON for modules and portals. |
| `crates/core/src/store.rs` | Database: records in transactions, export and import. Local file (redb) or `store/server.rs` (PostgreSQL, with a copy of everything in memory). |
| `crates/core/src/{config,setup,vault}.rs` | Paths and files, steps of the first setup, encrypted bot token. |
| `crates/core/src/modules.rs` | Installed modules and their checksums. |
| `crates/core/src/programs.rs`, `programs/` | Runs modules with own code (WebAssembly) in isolation; what they answer, goods and timers. |
| `apps/westmarch/src/main.rs` | Entry point; lists what each other module does. |
| `apps/westmarch/src/{cli,credentials,doctor,data_cli,module_cli}.rs` | Commands in the terminal: definition, setup, diagnosis, backup, modules. |
| `apps/westmarch/src/database.rs` | Opens the data, as a file or on a server. |
| `apps/westmarch/src/discord/mod.rs` | Connection, event loop, sending answers. |
| `apps/westmarch/src/discord/panel.rs` | Entry point for requests, main menu, modules. No network access. |
| `apps/westmarch/src/discord/{characters,quests,rules,economy,shop,trade,auctions,crafting,campaigns,maps,admin}.rs` | Pages of one topic. `ui.rs` has the building blocks. |
| `apps/westmarch/src/discord/delivery.rs` | Sends queued messages and posts, processes deadlines. |
| `apps/westmarch/src/discord/beyond.rs` | Loads characters from D&D Beyond or an uploaded file. |
| `apps/westmarch/src/ai.rs`, `discord/ai.rs` | Connection to the provider and `westmarch ai`; pages for questions and orders. |
| `apps/westmarch/src/download.rs` | The only code that fetches files from the internet; also prepares the connection to Let's Encrypt. |
| `apps/westmarch/src/update.rs`, `discord/updates.rs` | Replaces the program by a newer release; hints about new versions. |
| `apps/westmarch/src/lan.rs` | Access from the home network: private address, certificate in memory, redirect from HTTP to HTTPS on one port. |
| `apps/westmarch/src/setup_web.rs` | Temporary setup website. |
| `apps/westmarch/src/web/` | Website: `mod.rs` opens it and guards requests, `login.rs` codes and sessions, `api.rs` requests, `app.js` draws Discord's components. |
| `apps/westmarch/src/web/{internet,certificate,connections}.rs` | Website on the internet: port and state, certificate from Let's Encrypt, limits for strangers. |
| `apps/westmarch/src/discord/website.rs` | Page in Discord with the address of the website and the code for signing in. |
| `apps/westmarch/src/discord/members.rs` | Asks Discord who somebody is and what they may do; needed by the website. |
| `apps/westmarch/src/discord/programs.rs` | Pages of modules with own code, and enabling modules. |
| `apps/westmarch/src/discord/module_work.rs` | Loads for modules from permitted addresses and starts them when a timer has run out. |
| `modules/` | Own workspace for WebAssembly: `sdk` for authors, `examples`, finished `packages`. |
| `web/example` | Example of an own portal in one file. |
| `scripts/` | Packaging, release checks and the browser test. |
| `CHANGELOG.md` | What changed in which version, German and English. |
| `docs/de`, `docs/en` | Mostly plans. Only `alpha.md`, `gemeinschaft.md`/`community.md`, `module.md`/`modules.md` and `portal.md` describe what exists today. |

## Working style

- Code must be easy to read for humans: small functions, clear English names, one topic per file.
- Comments explain *why*. `NOTE:` marks a trap or a decision; read it before editing the lines below it, and add one when you find a new trap.
- The repository is public: no personal data, neither in code nor in commits, pull requests or documentation.
- When a goal, a decision or the state of a part changes, change this file in the same pull request.
- Stay with Rust. Prefer the standard library or an existing dependency over a new one.
- Documentation exists in German and English. Change both, and add an entry to `CHANGELOG.md`.
- Silbermoon speaks German: answer in German. User-visible texts need German and English (`Language::text`).

## Rules that must not be broken

1. **Secrets:** never print, log or commit tokens or passphrases. Replace errors from Discord and from configuration parsers with own texts, because they can quote secrets.
2. **Setup order:** vault, then runtime file, then clear the plaintext token (`core/src/setup.rs`). Never overwrite a valid file.
3. **File formats:** `credentials.toml`, `runtime.toml`, `modules.json`, `database.toml`, `ai.toml`, `westmarch.redb`, the folder `backups`, the tables on a PostgreSQL server, the folder `maps`, exports and module packages are in use. New database fields need `#[serde(default)]`; `KIND` names never change. Changing other fields, key derivation costs or `MODULE_API`/`PROGRAM_API` needs a new version and a migration.
4. **Modules** start disabled and are installed locally. The only other way is an order to the AI: an administrator writes address and checksum, confirms, and the module stays disabled. Always check the SHA-256 value first, also before running. Own code of modules runs only in `programs.rs`; its only ways out are `Call::answer` and `Call::check_load`, which check the permission. A module takes goods only from the person who clicks, never from others or by a timer. Administrators see all permissions before they enable a module, and an update disables it again. Never remove a call or change its meaning: modules of others depend on it (`PROGRAM_API`).
   After changing `modules/`, build the example again and update `modules/packages/*.wasm` with its checksum.
5. **Network access of modules:** only the destinations in the table of `docs/en/architecture.md` ("Network access of running modules"). The core makes the request; a module never gets a free network connection. Own website and channel of a module are chosen by administrators (`ModuleSettings`), never by the module. Package downloads come from GitHub only (`module_cli.rs`).
6. **Permissions** are checked on every action, not only when a button is shown.
7. **Setup website:** keep the exact Host/Origin checks, and never listen on all interfaces. Plain HTTP on the HTTPS port only gets a redirect to our own address, never to the Host header, and never reaches the website. `Referrer-Policy: no-referrer` breaks the form; HTTP/2 has no Host header.
   The website has the same rules. In the local network it uses plain HTTP, so it must never show secrets, and this port must never be opened to the internet. The website on the internet is separate: only with HTTPS, with sessions of its own, and without administrator rights (`Website::allowed`). It may listen on all interfaces, because nothing else of the bot is behind that port. Read nothing large before `visitor` has accepted the person.
   Portals of others (`Website::entrance`) are allowed one by one by administrators. They use a token of their own, never our cookie. Others depend on the requests listed in `docs/en/portal.md`: add to them, but never remove or change one. Every request except signing in starts with `Website::visitor`. Values from the browser can be made up, also those that Discord would refuse; pages must check every value.
8. **Community data:** decide everything in the core, inside one `Database::write`, so that checks and changes cannot be separated. XP change only through `book`; currencies, items and slots only through `economy::move_goods`, which saves the owner itself. Whoever pays confirms a `Quote`; keep that comparison, it stops double payments. Every way to end a trade or an auction must return or hand over the goods and delete the record in the same transaction, also when the feature is switched off. Queue messages with `notify`/`enqueue` in the same transaction; never send from a use case.
   Both kinds of database must behave the same, so go through `Read` and `WriteTx` only. On a server, every change replaces a mark (`store/server.rs`); keep that check, it stops two bots from overwriting each other.
9. **Game rules of the owner:** characters, quests and rules are always on; all other features start switched off (ask with `Settings::has`). The website for administrators is the only exception. Characters are never rejected automatically. Earning XP triggers neither a level-up check nor a message. Personal notes, protected warnings and campaign entries that are not public never appear in public posts, logs or archives. Persistent personal safety profiles live only in `boundaries.rs`; always check the owner or the explicitly consenting selected player's responsible DM in the core. Never copy them into quests, AI requests, public posts, module/portal summaries or test-server exports. Full operator backups contain readable text and must be protected.
   Hidden map layers, pins and places in the fog are removed in `Guild::map_view`, before the picture leaves the core. Never send them and rely on the other side to hide them.
10. **D&D Beyond:** contact it only for an explicit request of a player, when a moderator approves a character (compares it with what was submitted), or once before a session (`core/src/briefing.rs`). The owner approved this for the private project; commercial use must be clarified first.
11. **Permissions of administrators:** handing out permissions stays with administrators. Neither moderators nor modules or an AI may get around that. `settings::Right` lists what administrators can hand out; ask `Actor::may` or `require_right`, not `is_moderator`. Never add a right for settings, currencies, modules, the website or the rights themselves.
12. **AI:** keep the two paths apart. The answer to a question is shown as text and never read as a command (`Guild::ask_ai`). Orders only for administrators, checked when asking, confirming and carrying out; the AI can propose only what is in `ai::Command`, and nothing happens without a click. Never add a command for rights, money, items of players or secrets. No calls without an action of a person, and no contents in the prompt that the person cannot read. Never show or log errors of the provider; they can quote the key.
13. **Updates** happen only when the operator runs `westmarch update` in the terminal. Never let Discord, the website, modules or the AI start one. Compare the checksum before anything else, and keep the name and content of the packages (`scripts/package.py`): older versions look for exactly these.
14. **Test mode:** a copy uses the same bot, so Discord would let it write to the real server. New settings or records that lead to Discord or to an own website must be cleared in `test_mode::detach`, and every new kind of private message must respect `Settings::test`.
15. **Attribution:** the license requires the visible link to the original project (`ORIGINAL`) in every user interface.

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
scripts/certificate_test.sh                           # needs Pebble, see the script
scripts/postgres_test.sh                              # needs an installed PostgreSQL
```

`apps/westmarch/src/discord/tests.rs` runs the real event loop against a local imitation of Discord. It proves our logic, not Discord's current behavior: say so if a change was not tested with a real bot.

Never weaken or skip a test to make it pass. A security advisory is fixed by updating, not by ignoring it without a written reason.

## Release

Steps are at the top of `.github/workflows/release.yml`. The version is maintained only in `Cargo.toml`. Only the project owner decides about a release.
