# Alpha 0.1.0-alpha.3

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

The vault passphrase needs at least six characters; a longer one protects the token better if somebody copies the vault file. It encrypts the token with Argon2id and XChaCha20-Poly1305. Only after encryption, saving and re-reading are verified is the plaintext bootstrap value cleared. Old backups and deleted plaintext copies may still contain secrets. For unattended service operation, the operator may supply the passphrase via `WESTMARCH_VAULT_PASSWORD` in a protected service context; never store it in Git, command arguments or publicly readable files. Without the passphrase the vault is inaccessible; a dedicated reconfiguration/rotation wizard is not yet available.

### Method B: temporary local HTML5 setup

```bash
westmarch setup-web
```

Starting without a subcommand also launches the setup website if the runtime configuration is absent (default port 8088, adjustable with `--port`). If the preferred port is taken or not permitted (e.g. 80 or 443 without special privileges), the bot automatically uses the first free simple fallback port: 4040, 5050, 6060, 7070, 8080 or 9090. Use the address and random single-use setup code shown on the **local** console. It binds to loopback by default (`http://127.0.0.1:8088`), accessible from another computer via an SSH tunnel, or directly with `--lan`; see [Raspberry Pi without a screen](#raspberry-pi-without-a-screen). The listener times out, stops on successful setup and can be stopped with Ctrl+C. It is not the public web portal.

#### Access from the home network

```bash
westmarch setup-web --lan
```

The bot detects the private IPv4 address of the computer itself. If there are several, e.g. because of a VPN or Docker, it asks; if nobody can answer, it lists them, and `--bind` selects one. For this address it makes a certificate that is valid for this setup only. The private key stays in memory, is never saved, and is gone afterwards.

The browser warns, because nobody else knows this certificate. Before continuing, compare the **SHA-256 fingerprint** in the certificate details of the browser with the value in the console; upper or lower case and colons do not matter. If it differs, close the page and enter nothing.

Opening `http://` by mistake redirects to `https://` on the same port. The bot accepts no input without encryption.

#### Your own certificate

Instead of `--lan`, you can use your own HTTPS certificate with a matching IP SAN:

```bash
westmarch setup-web --tls-cert /protected/cert.pem --tls-key /protected/key.pem
```

If exactly one private IPv4 interface is detected, that address is selected; otherwise use the safe loopback default. `--bind` explicitly selects an existing private local address and `--port` selects the port. With the default ports 80 (HTTP) and 443 (HTTPS) the address also works without a port number. No automatic wildcard binding; non-loopback LAN access without TLS and public addresses are rejected. With your own certificate, do not ignore browser warnings; use CLI or the protected SSH tunnel instead. For startup without a subcommand, provide TLS files via `WESTMARCH_SETUP_TLS_CERT` and `WESTMARCH_SETUP_TLS_KEY`, and the port via `WESTMARCH_SETUP_PORT`. After the setup there is the [website for administrators](community.md#website-for-administrators).

## Raspberry Pi without a screen

You need a 64-bit Raspberry Pi OS, the package `linux-aarch64` and SSH access from your PC. `pi` and `raspberrypi` stand for your own user and device name.

1. Log in with SSH, unpack the package into its own folder and start the setup:

   ```bash
   ssh pi@raspberrypi
   mkdir -p ~/westmarch && cd ~/westmarch
   unzip ~/westmarch-*-linux-aarch64.zip
   chmod +x westmarch
   ./westmarch setup-web --lan
   ```

2. Open the `https://` address shown on your PC, compare the SHA-256 fingerprint as [described above](#access-from-the-home-network), and fill in the form with the setup code from the console. You have 15 minutes; after that, simply start the command again.
3. Test the bot with `./westmarch run` and stop it with Ctrl+C.

It also works without `--lan`:

- **Terminal only:** `./westmarch setup` asks for everything directly in the SSH session.
- **SSH tunnel:** Start `./westmarch setup-web` on the Pi, run `ssh -L 8088:127.0.0.1:8088 pi@raspberrypi` in a second terminal on your PC, and open `http://127.0.0.1:8088`. If the bot shows a different port, use it in both places of the tunnel.

### Start automatically

The package contains the example file [westmarch.service](../../config/westmarch.service) for systemd. Adjust user and paths in it. The vault passphrase goes into a file that only root can read:

```bash
sudo install -m 600 /dev/null /etc/westmarch.env
sudo nano /etc/westmarch.env
```

It contains a single line with your own passphrase. The single quotes keep special characters unchanged; the passphrase itself must not contain one:

```text
WESTMARCH_VAULT_PASSWORD='my passphrase'
```

Then set up the service:

```bash
sudo cp westmarch.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now westmarch
systemctl status westmarch
```

`journalctl -u westmarch` shows its messages. Before an update or `westmarch data export`, stop the bot with `sudo systemctl stop westmarch`.

## Update

Versions after 0.1.0-alpha.3 install newer ones on command; coming from 0.1.0-alpha.3, replace the program by hand once. Stop the bot, then in the folder of the program:

```bash
./westmarch update --check    # only shows whether there is a new version
./westmarch update            # backs up the data, asks and installs
./westmarch update --undo     # back to the version before
```

The bot downloads the package for your device from GitHub, compares the checksum and starts the new version once as a test. If something does not work, everything stays as it was. The old program is kept as `westmarch-previous`. An older version sometimes cannot read the data of a newer one; the [backup](community.md#backup-and-move) made before the update then helps.

If you want to be told, switch on "Hints about new versions" under **Settings**. The bot then asks GitHub once a day, and mentions new versions in the main menu of administrators and in the channel for moderators. It never installs anything by itself.

## Discord

After successful `westmarch run`, the bot registers its two guild slash commands on the configured server only. Use a **dedicated** Discord application; registration replaces its existing guild commands in that guild.

- `/westmarch`: private main menu with the original project link, the enabled features and an active modules button; a module can be opened from the resulting list with a selection menu.
- `/wm-module action:list`: module list (administrators also see disabled packages).
- `/wm-module action:open id:...`: opens an **enabled** module.
- `/wm-module action:enable id:...` or `disable`: only Discord administrators. Dependencies are checked; state is persisted. Modules with own code show first what they may do; "Manage modules" in the main menu opens the same page.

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

Local CLI also supports `westmarch module download <HTTPS-URL> --sha256 <VERIFIED_SHA256>`. Only GitHub addresses over HTTPS are permitted, also for redirects (at most five), so files from GitHub Releases work as well. Install packages from other sources as a local file. The verified SHA-256 value remains decisive. Package limit is 8 MiB. Downloading is an explicit local operator action, not a Discord command. Installation alone enables nothing. An intentionally configured local CA certificate bundle in `SSL_CERT_FILE` is honored for module downloads; HTTPS verification stays enabled.

There are two kinds: panels show fixed texts (TOML, `core_api = 1`). Modules with own code (`.wasm`, `core_api = 2`) run in isolation and may only do what an administrator sees when enabling them; [how to build them](modules.md). No silent updates or automatic downloads. Local state is retained on disabling.

Since 0.1.0-alpha.2 the bot additionally supports controlled updates and removal of declarative packages:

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
- Package operations (install, update, removal) are deliberately local operator commands; Discord administrators can still list/open/enable/disable installed packages.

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

The module state is in an atomically written, locked JSON registry; all data about characters, quests and rules is in a local database, see [characters, quests and rules](community.md). If you like, it can be on a [PostgreSQL server](community.md#data-on-a-postgresql-server). The [AI](community.md#ai) is off until a provider is configured. The bot creates no channels or roles. Use a separate test server and avoid production data. Do not casually delete existing files.
