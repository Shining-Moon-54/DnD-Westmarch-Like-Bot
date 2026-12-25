# Notes for AI assistants and new contributors

Read this before changing code. It lists what is easy to break and hard to see.

## Map

| Path | Responsibility |
|---|---|
| `crates/core` | All rules: configuration, setup steps, vault, module registry. Knows nothing about Discord or HTTP. |
| `apps/westmarch/src/main.rs` | Entry point; lists what each other module does. |
| `apps/westmarch/src/discord/mod.rs` | Connection, event loop, sending answers. |
| `apps/westmarch/src/discord/panel.rs` | Everything users see in Discord. No network access. |
| `apps/westmarch/src/setup_web.rs` | Temporary setup website. |
| `scripts/` | Packaging, release checks and the browser test. |
| `docs/de`, `docs/en` | Mostly plans. Only `alpha.md` describes what exists today. |

## Working style

- Code must be easy to read for humans: small functions, clear English names, one topic per file.
- Comments explain *why*. `NOTE:` marks a trap or a decision; read it before editing the lines below it, and add one when you find a new trap.
- Stay with Rust. Prefer the standard library or an existing dependency over a new one.
- Documentation exists in German and English. Change both, and add an entry to `CHANGELOG.md`.
- The project owner speaks German. User-visible texts need German and English (`Language::text`).

## Rules that must not be broken

1. **Secrets:** never print, log or commit tokens or passphrases. Replace errors from Discord and from configuration parsers with own texts, because they can quote secrets.
2. **Setup order:** vault, then runtime file, then clear the plaintext token (`core/src/setup.rs`). Never overwrite a valid file.
3. **File formats:** `credentials.toml`, `runtime.toml`, `modules.json` and module packages are in use. Changing fields, key derivation costs or `MODULE_API` needs a new version and a migration.
4. **Modules** start disabled, are data only, and are installed locally, never from Discord. Always check the SHA-256 value first.
5. **Network access of modules:** only the destinations in the table of `docs/en/architecture.md` ("Network access of running modules"). The core makes the request; a module never gets a free network connection. Package downloads come from GitHub only (`module_cli.rs`).
6. **Permissions** are checked on every action, not only when a button is shown.
7. **Setup website:** keep the exact Host/Origin checks, and never listen on all interfaces. `Referrer-Policy: no-referrer` breaks the form; HTTP/2 has no Host header.
8. **Attribution:** the license requires the visible link to the original project (`ORIGINAL`) in every user interface.

## Performance

The owner weighs improvements like this: response time 1.3, CPU load 1.0, memory 0.6.

- The whole program runs on one thread, which is the fastest variant for this workload. Anything slow or blocking (`ModuleStore`, `persist`, `Vault`) must go through `tokio::task::spawn_blocking`, or it stops the bot. Only `ModuleStore::cached` is safe to call directly.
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
node scripts/browser_test.js target/debug/westmarch   # needs playwright-core and Chrome
```

`apps/westmarch/src/discord/tests.rs` runs the real event loop against a local imitation of Discord. It proves our logic, not Discord's current behavior: say so if a change was not tested with a real bot.

Never weaken or skip a test to make it pass. A security advisory is fixed by updating, not by ignoring it without a written reason.

## Release

Steps are at the top of `.github/workflows/release.yml`. The version is maintained only in `Cargo.toml`. Only the project owner decides about a release.
