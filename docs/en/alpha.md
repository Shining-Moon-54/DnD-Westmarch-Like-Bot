# Core alpha 0.1.0-alpha.1

[Deutsch](../de/alpha.md) · [Index](README.md) · [Planned features](roadmap.md)

This is the first executable core, not a production-ready Westmarch manager. The complete planned feature set remains in the planning documentation.

## Install and start

Building from source requires a current stable Rust toolchain with Cargo (locally tested with Rust 1.100.1). Native Linux x86_64 was used for compilation and offline tests. Other platforms must actually pass CI; the matrix is not a compatibility guarantee.

```bash
cargo build --locked --release -p westmarch
./target/release/westmarch --help
./target/release/westmarch init
```

On Windows the program is `westmarch.exe`. CI's ZIP packages contain the binary and license. Use `--data-dir /path/to/instance` to change the runtime directory; default `./westmarch-data`. Use the same option before every command for the same instance. Only trusted local users should read/write this directory.

## Your own Discord application

1. Create your own application and bot in the [Discord Developer Portal](https://discord.com/developers/applications). Never publish its token in Discord, GitHub or chat.
2. Configure Guild Install with `bot` and `applications.commands`; the core menu needs no Administrator permission or privileged Gateway intents. Approve installing on your own server.
3. Enable Discord developer mode and copy the server ID.
4. Use either setup method below. The wizard checks the token and guild access; if the bot is not installed yet, it shows the invitation link.

### Method A: local file or terminal

```bash
westmarch init
westmarch setup
westmarch run
```

`init` creates `westmarch-data/bootstrap.toml` if no configuration exists. Optionally enter `language = "en"`, `guild_id` and `bot_token`; empty values are prompted during setup (hidden token entry). Prefer hidden entry instead of storing the token in plaintext. The file has only the three fields in [bootstrap.example.toml](../../config/bootstrap.example.toml).

Use a strong, unique vault passphrase of at least twelve characters. It protects the token using Argon2id and XChaCha20-Poly1305. Only after encryption, saving and re-reading are verified is the plaintext bootstrap value cleared. Old backups and deleted plaintext copies may still contain secrets. For unattended service operation, the operator may supply the passphrase via `WESTMARCH_VAULT_PASSWORD` in a protected service context; never store it in Git, command arguments or publicly readable files. Without the passphrase the vault is inaccessible; a dedicated reconfiguration/rotation wizard is not yet available.

### Method B: temporary local HTML5 setup

```bash
westmarch setup-web
```

Starting without a subcommand also launches the setup website if the runtime configuration is absent (default port 8088, adjustable with `--port`). If the preferred port is taken or not permitted (e.g. 80 or 443 without special privileges), the bot automatically uses the first free simple fallback port: 4040, 5050, 6060, 7070, 8080 or 9090. Use the address and random single-use setup code shown on the **local** console. It binds to loopback by default (`http://127.0.0.1:8088`), accessible on a remote Pi via an authenticated SSH tunnel, for instance. The listener times out, stops on successful setup and can be stopped with Ctrl+C. It is not the public web portal.

Direct LAN access **requires** a verifiable HTTPS certificate with matching IP SAN and its private key:

```bash
westmarch setup-web --tls-cert /protected/cert.pem --tls-key /protected/key.pem
```

If exactly one private IPv4 interface is detected, that address is selected; otherwise use the safe loopback default. `--bind` explicitly selects an existing private local address and `--port` selects the port. With the default ports 80 (HTTP) and 443 (HTTPS) the address also works without a port number. No automatic wildcard binding; non-loopback LAN access without TLS and public addresses are rejected. Do not ignore certificate warnings; use CLI or the protected SSH tunnel instead. For startup without a subcommand, provide TLS files via `WESTMARCH_SETUP_TLS_CERT` and `WESTMARCH_SETUP_TLS_KEY`, and the port via `WESTMARCH_SETUP_PORT`. Automatic certificate provisioning and persistent local administration after setup are planned, not alpha features.

## Discord

After successful `westmarch run`, the bot registers its two guild slash commands on the configured server only. Use a **dedicated** Discord application; registration replaces its existing guild commands in that guild.

- `/westmarch`: private main menu with the original project link, the enabled features and an active modules button; a module can be opened from the resulting list with a selection menu.
- `/wm-module action:list`: module list (administrators also see disabled packages).
- `/wm-module action:open id:...`: opens an **enabled** panel module.
- `/wm-module action:enable id:...` or `disable`: only Discord administrators. Dependencies are checked; state is persisted.

Discord suggests matching modules for the `id` field; there is no need to know the ID by heart.

Live Discord testing requires an operator-provided test application; offline tests use no real tokens.

## Separately downloadable modules

First install has no installed or enabled modules. The optional [Welcome package](../../modules/packages/welcome.toml) demonstrates the standalone data package format. Verify the SHA-256 value in the [checksum file](../../modules/packages/welcome.toml.sha256). Obtain package and digest through a trusted channel (a checksum alone does not establish publisher identity).

```bash
westmarch module install welcome.toml --sha256 <VERIFIED_SHA256>
westmarch module list
westmarch module enable welcome
westmarch module disable welcome
```

Local CLI also supports `westmarch module download <HTTPS-URL> --sha256 <VERIFIED_SHA256>`. Only GitHub addresses over HTTPS are permitted, also for redirects (at most five), so files from GitHub Releases work as well. Install packages from other sources as a local file. The verified SHA-256 value remains decisive. Package limit is 64 KiB. Downloading is an explicit local operator action, not a Discord command. Installation alone enables nothing. An intentionally configured local CA certificate bundle in `SSL_CERT_FILE` is honored for module downloads; HTTPS verification stays enabled.

API version 1 deliberately accepts only declarative panel modules (TOML, `kind = "panel"`); no downloaded native/Wasm/script code is executed. A later isolated executable plugin interface will support the planned functional modules. No silent updates or automatic downloads. Local state is retained on disabling.

The development revision after `Alpha_01` additionally supports controlled updates and removal of declarative packages (not in the published Alpha_01 executable):

```bash
westmarch module disable welcome
westmarch module update welcome welcome-new.toml --sha256 <VERIFIED_SHA256>
westmarch module list
westmarch module enable welcome
```

Alternatively: `westmarch module update-download welcome <HTTPS-URL> --sha256 <VERIFIED_SHA256>`. The same download limits and TLS rules apply as for installation. The example assumes a separately supplied newer file; no updated Welcome package is bundled.

- An update requires the selected module ID, a compatible API and a strictly newer SemVer version (build metadata alone is not sufficient). Disable the active version first, along with its enabled dependants. New dependencies must be explicitly installed and enabled before reactivation. Cycles introduced by a candidate package are rejected during installation/update.
- Successful updates remain disabled. No downgrade, automatic update or activation; validation failures leave the existing registry entry unchanged.
- `westmarch module disable welcome` followed by `westmarch module remove welcome` removes only the disabled registry entry; installed dependants (including disabled ones) must be removed or suitably updated first. The command does not delete configuration, external package files or other data. Stop the bot and make a protected backup of the data directory before maintenance.
- Package operations (install, update, removal) are deliberately local operator commands; Discord administrators can still list/open/enable/disable installed packages. No executable plugins, code downloads or database migrations.

## Diagnostics and limits

```bash
westmarch doctor
westmarch doctor --online
cargo test --locked --workspace
```

`doctor` changes nothing and contacts Discord only with `--online`. It returns 0 for a complete or not yet configured instance, and nonzero for an interrupted setup, damaged files or a wrong data directory.

- **Interrupted:** run `westmarch setup` (or `setup-web`) again with the same data. Valid files are kept; only missing steps are completed.
- **Damaged:** restore the file marked by `doctor` from a backup, or move it to a safe place and start the setup again.
- **Incompatible modules:** they count as disabled and do not block other modules. Update them with `module update` or remove them with `module remove`.

The module state is in an atomically written, locked JSON registry; all data about characters, quests and rules is in a local database, see [characters, quests and rules](community.md) (development branch, not in the published Alpha_01). PostgreSQL, campaigns, currencies, shop, auctions, maps, web portal, AI, updater and executable plugins follow the [roadmap](roadmap.md). The bot creates no channels or roles. Use a separate test server and avoid production data. Do not casually delete existing files.
