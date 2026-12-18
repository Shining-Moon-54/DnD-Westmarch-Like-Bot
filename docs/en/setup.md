# Setup and hosting (proposal)

[Index](README.md) · [Deutsch](../de/einrichtung.md)

This document describes the full **planned** setup wizard. Executable commands and the reduced configuration of the first core version are in [Alpha](alpha.md).

## 1. Discord application

1. Create your own application in the [Discord Developer Portal](https://discord.com/developers/applications).
2. Obtain its bot token. Never publish it, share it via Discord or commit it to the repository.
3. Configure Guild Install with `bot` and `applications.commands`; the wizard looks up the application ID and generates an installation link with necessary permissions.
4. Invite it to your Discord server. An authorized server operator must approve installation.
5. The bot uses Gateway and REST, registers required slash commands itself and limits operation to the configured server.

Request only necessary permissions/intents. Channel, role and forum permissions depend on the enabled module. Discord forums require Community features; explain how to enable them or offer text channels/threads where unavailable.

## 2. First run

The core creates an empty local `bootstrap.toml` (reduced alpha template: [bootstrap.example.toml](../../config/bootstrap.example.toml)). The token may be entered in an access-restricted file; direct hidden input should be available as an alternative. The wizard validates the token, saves it in an appropriate platform secret store, tests retrieval and only then atomically replaces plaintext with a reference. Never log the token. Deleting a plaintext file does not guarantee deletion from old backups or SSD blocks.

Steps: language, Discord credentials, invitation, guild selection, permissions, storage, secure credentials, optional modules, channels/roles, final checks. Modes: individual guided steps, grouped steps or automated execution based on configuration. Persist safe progress and resume after interruption; preview and confirm changes to Discord structures. All optional modules default to off.

For each feature: create a new channel, select an existing compatible channel, operate without a dedicated channel where meaningful, or disable it. Check channel type and permissions. Persist category, channel, forum, post, message and role IDs; reconcile only owned resources idempotently. Never modify or remove unrelated channels/roles without approval.

### Temporary local administration website

On first run, core detects suitable private network interfaces (RFC 1918 IPv4: 192.168/16, 10/8, 172.16/12; private IPv6 where applicable). When an eligible interface is unambiguous, automatically start a temporary local setup server, e.g. `https://192.168.178.42:8088` (example address and configurable port). Display address and single-use setup code only on the local console or in a protected local file. A private IP does not imply a trusted environment; if interface selection is ambiguous or cloud/VPN operation is detected, default safely to loopback and require explicit opt-in. Never automatically create port forwarding or bind publicly.

Operators may use a PC, smartphone or tablet on the same network before configuring the Discord token. Same steps, previews and resumption as CLI; enter Discord, database and other credentials only over an authenticated protected connection (HTTPS with verifiable certificate or protected tunnel). No secrets in URLs, browser storage, public API or logs. Short-lived setup code, attempt limits, revocable sessions; LAN access alone is not admin authorization.

After setup, operators can shut down the local administration website (recommended default: stop), keep it running optionally or re-enable it later locally via CLI. Shutting down closes the listener and sessions without stopping the bot, database or public web portal. No optional modules are enabled as a side effect.

References: [RFC 1918](https://datatracker.ietf.org/doc/html/rfc1918), [OWASP TLS](https://cheatsheetseries.owasp.org/cheatsheets/Transport_Layer_Security_Cheat_Sheet.html).

Proposed commands (not implemented):
```text
westmarch setup --guided
westmarch setup --resume
westmarch setup --check
westmarch setup --local-web
westmarch setup --stop-local-web
westmarch module list
westmarch module enable quests
westmarch module disable ai
westmarch config validate
westmarch diagnostics
```

## 3. Hosting options

| Mode | Bot/API | Data | Website |
|---|---|---|---|
| Standalone | Own PC, Pi or server | Local | Not required |
| Hybrid | Own Pi/VPS | Local or PostgreSQL | Optional static freehost |
| Cloud | Suitable Rust host/VPS | PostgreSQL and optional object storage | Any compatible webspace |

Planned profiles: [Cloudflare Pages](https://pages.cloudflare.com/), [InfinityFree](https://www.infinityfree.com/), [Vercel](https://vercel.com/), [Netlify](https://www.netlify.com/); database [Supabase](https://supabase.com/) or [Neon](https://neon.com/); media [Cloudflare R2](https://developers.cloudflare.com/r2/) or S3-compatible storage. Free tiers, sleep behavior, quotas and terms can change; verify before deployment. No provider is mandatory. Setup does not create external accounts without the operator.

The bundled website must run without PHP or Node on the hosting provider. Deployment adapters will be implemented only for suitable upload/deployment APIs. Alternatives: ZIP export, manual upload (SFTP/FTPS or host file manager), or a custom REST frontend with any framework, language or host; only the bundled static client must work without an additional host runtime. The API must be reachable by users when the web portal is active; configure HTTPS, allowed origins and browser authentication separately. Discord-only mode does not require a publicly reachable web server.

References: [Discord developer quickstart](https://docs.discord.com/developers/quick-start/getting-started), [Discord forums](https://support.discord.com/hc/en-us/articles/6208479917079-Forum-Channels-FAQ).
