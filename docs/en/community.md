# Using characters, quests, campaigns, currencies, the shop, trading and maps

[Index](README.md) · [Deutsch](../de/gemeinschaft.md)

Describes what the bot can do. Trading, auction house, crafting and maps were added after 0.1.0-alpha.3. Account, shop and campaigns are available since 0.1.0-alpha.3, everything else since 0.1.0-alpha.2. Everything runs through `/westmarch` in Discord; administrators can open the same pages in the [browser](#website-for-administrators) as well. Tested with a local imitation of Discord, not with a real server yet.

## Switching on (administrator)

Characters, quests and rules are always on. Everything else is off unless it was chosen during setup. `/westmarch` → **Settings**:

1. Choose **optional features**: currencies and account, shop and inventory (need currencies), campaigns, trading, auction house and crafting (each needs the shop), maps, [website for players](#website-for-players), [AI](#ai), [automatic backups](#backup-and-move), [hints about new versions](alpha.md#update).
2. Set the **moderator role** (reviews characters, maintains rules) and the **DM role** (offers quests). Administrators can always do both. For more detail see [Hand out rights](#hand-out-rights).
3. Choose the **channel for quest posts**. The bot needs "View Channel" and "Send Messages" there. Without a channel, quests work through the menu only.
4. Buttons below: quest rules, level costs, rewards, contents and forum.

| Setting | Meaning |
|---|---|
| Minimum number of players | For every quest. A higher value of the quest wins; the DM does not count. |
| Check minimum/maximum level | Switched separately. Only enabled checks count; limits are inclusive. |
| Give places automatically | In order of application at the deadline, moving up after withdrawals. Otherwise the DM chooses. |
| Time zone | For times people type. Discord shows everyone their own local time. |
| Level costs | Start value plus increase per level, and exceptions like `3=14, 4=12`. The complete table is shown afterwards. |
| Rewards | XP per quest and per hour, separately for players and DM. Percent by difficulty, e.g. `hard=150`. Only the result is rounded down. |
| Allowed/blocked contents | Marks entries in the review report. Blocked wins. Nothing is ever rejected automatically. |

## Hand out rights

`/westmarch` → **Hand out rights**, for administrators only. Each right can be given to up to ten roles; they replace the usual ones. **Usual** restores the old state, **Administrators only** takes the right from everybody else.

| Right | Usual |
|---|---|
| Review characters and correct XP, manage quests of others, edit rules, view and correct accounts, manage catalogue and shop, manage recipes, cancel auctions of others | Moderators |
| Offer quests, shape campaigns, edit maps | Moderators and DMs |

Settings, currencies, modules, the website and handing out rights always stay with administrators. Changes apply at once. Whoever shapes campaigns or edits maps also sees there what is meant for DMs only. "@everyone" does not count as a role.

## Website for administrators

Shows the same pages as Discord, with more space and file selection. It is on from the start, and reachable only from the network in which the bot is running. After [switching it on](#website-for-players), players can use it as well.

1. In Discord, `/westmarch` → **Website** → **Code for signing in**. The code is valid for five minutes and works once.
2. Open one of the addresses shown there in a browser, e.g. `http://192.168.0.5:8088`, and enter the code. `127.0.0.1` works only on the device of the bot itself.

- You are signed out after 24 hours without use, after seven days at the latest, and whenever the bot restarts. "Sign out everywhere" in Discord ends it immediately on all devices.
- For every request the bot checks which rights the person has right now. Removed rights take effect after one minute at the latest.
- Switch it off or change the port: **Website** → **Website settings**. If the port is taken, the bot uses 4040, 5050, 6060, 7070, 8080 or 9090.
- The connection is not encrypted (HTTP). Whoever can listen in on the same network sees the pages and could take over the session. Do not use it in foreign or public networks, and **never open this port in the router**. There is a separate, encrypted way for the internet. The bot token and the passphrase never appear on the website.

## Website for players

Off at first. Players see the same pages as in Discord and sign in the same way: `/westmarch` → **Website** → **Code for signing in**. Switch it on under **Website** → **Website settings** → "For players too". Without a domain it is reachable in the local network only.

### Put it on the internet

The bot puts the website on the internet itself and gets the certificate for HTTPS. You need no web server of your own.

1. **Get a domain** that points to your internet connection. If your address changes regularly, a dynamic DNS service helps; many routers report new addresses automatically. A subdomain like `westmarch.example.org` is enough.
2. **In the router**, forward port **443** (TCP) to the device of the bot, to port **8443** there. A rented server has no router: redirect port 443 to 8443 there, or allow the program to use port 443 and enter 443 as the port for the internet.
3. In Discord, **Website** → **Website settings**: choose "For players too" and enter the domain.
4. After about a minute the page **Website** shows the address. If something is wrong, administrators see the reason there. The bot tries again every 15 minutes, later every six hours, and at once after a restart.

Good to know:

- **No administration from the internet:** settings, modules and rights are not available there, not even for administrators, only in Discord and in the local network. Rights of roles, such as those of moderators and DMs, apply everywhere.
- **Certificate:** it comes free of charge from [Let's Encrypt](https://letsencrypt.org) and is renewed automatically. By entering the domain you agree to its [terms](https://letsencrypt.org/repository/). The name of the domain becomes visible in public lists, as with every certificate. Certificate and key are in `website-certificate.json` in the data directory; do not share this file.
- **No access from outside possible?** Some connections have no public IPv4 address of their own ("DS-Lite", "CGNAT"). Then the domain has to point to the IPv6 address of the device, and the router has to open port 443 for it. With IPv6 the router does not redirect to another port, so enter 443 as the port for the internet; on Linux the program needs a permission for that, see below. Or ask your provider for a public IPv4 address.
- **The address does not work at home?** Some routers cannot reach their own domain from inside. Use the address in the local network there.
- **Port 443 on Linux:** add the line `AmbientCapabilities=CAP_NET_BIND_SERVICE` below `[Service]` in `westmarch.service`.
- **Own design:** other websites can use the data of the bot, see [Build your own portal](portal.md).
- **Switching off:** deselect "For players too" or empty the domain. All sessions from the internet end at once.

## Characters and level-ups

- Create one from a D&D Beyond link (character set to "Public" there), an uploaded JSON file, or by hand. Moderators see all imported entries and approve, request changes or reject. When approving, the bot compares once more with what was submitted, for linked characters directly with D&D Beyond. Only if something has changed, it shows the differences; the moderator can approve anyway.
- **Review report:** every stored imported entry, including allowed and unknown class/species features, is shown with its decisive match (name or the general `homebrew` entry) against the current lists. A block takes precedence over an allowance; no match means unknown, not approved by the bot. The counts and blocked entries come first. Long Discord reports include the full text in `details.txt`; the browser shows the full text directly. Missing imported data cannot be checked. This is a list comparison, not full character validation (such as prerequisites or versioned rule IDs); the moderator still decides. The report is private.
- **Retiring** is possible only when nothing is open anymore: no running quest, auction, highest bid, trade offer or crafting.
- The bot contacts D&D Beyond only when a player explicitly asks for it, when a moderator approves a character, and once before a session. The interface is not official. The project owner approved its use for this private project; **a commercial project has to clarify it first.**
- XP never trigger a level-up or a message. The player chooses "Check level-up", starts it, changes the level on D&D Beyond themselves and finishes it. Only then are the XP charged, exactly once; the price is fixed at the start.
- For linked characters D&D Beyond must show the new level. The bot trusts the content of an uploaded file.
- XP corrections by moderators need a reason and appear in the history.

## Quests

Draft → publish → applications → choose players → start → complete.

- **Apply** offers only suitable characters and names the reason for the others. The optional application note is visible to quest managers and deleted when the quest ends. It is separate from the durable safety profiles.
- When levels, limits or settings change, the bot checks open applications again and informs those affected privately. Running quests stay unchanged.
- **Deadline:** with too few applications in total, the quest is cancelled. Otherwise the bot reminds the DM to choose. **Start:** with too few selected players, it is cancelled.
- **Before the session:** one hour before the start, at the latest when the quest is started, the DM privately receives the links to the characters. The bot loads them once from D&D Beyond and checks the level and the blocked contents. Only if something is wrong it is mentioned, and the moderators are told as well: in the **channel for moderators** (Settings → Contents and forum), otherwise privately whoever approved the character. This never stops the quest.
- **What is checked:** the level compared to the bot, and names on the list "Blocked contents" (species, class, subclass, background, feats, spells, items, features). Not checked are ability scores, hit points, the number of spells, and characters without a link.
- **Complete:** confirm duration and attendance, then the bot pays the XP exactly once. DM XP collect on the account; the administrator decides whether they can be given to own characters.
- Private messages blocked? Then the text waits in the main menu.

## Personal safety boundaries

Open **My safety boundaries** from the main menu, or **Safety boundaries** on your own character. Save hard limits, soft limits, advance warnings and other notes independently for the account and for each character. Each is private by default. Opt in separately to sharing a profile with the responsible DM of any open or running quest for which you are selected. Before selection, after deselection or after the quest ends, this access is unavailable. Admins and moderators do not get an override. The DM receives only a generic reminder and reads the current profile on the private quest page. Nothing is copied into the application, archive, public posts, AI requests or module/portal summaries.

Edit, revoke consent or delete one profile or all profiles at any time, including through the authenticated personal panel. Retiring a character removes its character-specific profile. This is not an automated content rejection system. Keep disclosures confidential; already viewed information cannot be recalled. Full database exports and backups contain the saved profiles as readable text. Old backups may still contain deleted information: restrict access and manage retention/deletion separately. Copies for the test server exclude these profiles, and detaching a restored production backup removes them.

## Rules

Moderators write drafts and publish them explicitly. Old versions stay available. Players browse and search in the menu. If a forum is configured, the bot creates one post per rule and updates it; deleted posts are created again with the next change.

## Currencies and account

- **Create** (administrator): `/westmarch` → **Account** → **Manage currencies**. You decide about names, symbols and amounts; the bot prescribes nothing. Whether a currency belongs to the account or the character, and its number of decimals, are fixed after creation.
- **Rewards** per quest and per hour, separately for players and DM. The percentages by difficulty apply as for XP. They are paid together with the XP when the quest is completed, exactly once. DM rewards always go to the account.
- **For DMs only:** only DMs earn and use such currencies. People who lose the role keep the balance.
- **Exchange** works only in the directions you create. Rate, extra per character level, fee and minimum level are configurable. Only whole steps are exchanged, so nothing is lost by rounding.
- Before every exchange and purchase the bot shows price and balance. If either changes before the confirmation, nothing is booked. Double clicks do not pay twice.
- Moderators correct balances and items on the review page of a character, always with a reason. This is also the way to take back a purchase. Every booking appears in the history.

## Shop and inventory

- **Catalogue** (moderators): create items one by one or paste a list, one per line: `name | category | rarity | source | description`. Existing names stay unchanged. Enter only contents you are allowed to use; for SRD contents, state the license as source.
- **Offers:** currency, price, stock, maximum per person, minimum level and role. One item can have several offers. Names of items and currencies are unique.
- **Unlocks** belong to the account instead of a character, for example a special species. The bot remembers them but grants no Discord roles.
- **Character slots:** "Manage currencies" can limit the number of characters per person. The shop can sell more places, at most 25 in total.
- Players see their items on the page of the character under **Inventory** and can use them up there.

## Trading and auction house

Only what you release can be traded: currencies with "Tradable" when creating or editing them, items with "Allow trading" in the catalogue. Currencies for DMs cannot be released.

- **Trading:** a player offers something to a certain person, for example `2 Healing Potion` for `50 Gold`, or gives it away. Only this person can accept or decline. After seven days without an answer everything returns. One person can have at most five open offers to the same other person.
- **Auctions:** items with a start price, an optional buyout and a duration. Whoever is outbid gets the bid back at once, and a message. After the first bid only moderators can cancel.
- The bot sets aside what is offered or bid, so it cannot be spent twice. If you switch trading or the auction house off, everyone gets their things back.
- **Account → Manage currencies → Trading rules:** fees in percent (only on currencies, rounded down; they leave circulation), bid step, longest duration. Deals between characters of the same person are blocked and can be allowed separately for trading and the auction house.

## Crafting

- Moderators create recipes in the catalogue at the finished item: number, ingredients per line like `2 Iron` or `50 Gold`, duration in hours, minimum level.
- The ingredients are used up at the beginning. A character crafts one thing at a time and receives it when the time is over, with a message.
- **Downtime:** create a currency for it, for example "Downtime days", give it as a quest reward and require it as an ingredient.

## Campaigns

Campaigns are story arcs for the whole server. Any DM can continue them.

- Entries are chapters, events, states of the world, NPCs or factions. They are visible to everyone, to participants and DMs, to DMs only, or only to you. The bot does not show private entries to moderators either; whoever can export the database can read them.
- If two DMs change the same entry at the same time, the second one overwrites nothing and is asked to open it again. The last 20 versions stay available to DMs.
- The DM chooses the campaign on the page of a quest. After completion the quest appears there, and the people present count as participants.

## Maps

**Maps** in the menu opens a map as a picture. The arrows move the section, ➕ and ➖ zoom up to the original size.

- **New map (DMs):** upload a PNG file, up to 64 MiB and at most as large as Discord allows. Put larger files into the folder `maps/import` in the data directory first and choose them in the form; this moves the file to the map. Up to 49,152 pixels per side and one billion in total are possible. Please save JPEG, WebP and interlaced PNG files as normal PNG first.
- **Markers** have a number in the picture and a text in the menu below. Everyone sees red ones, only DMs see violet ones.
- **Layers** are further PNG images of exactly the same size, usually transparent, for example roads or secret passages. Each is visible to everyone or to DMs only.
- **Fog** hides the whole map until DMs reveal parts of the shown section. Markers in the fog stay secret too. DMs see hidden places darkened and can check with **Player view** what players see. Hidden places are painted over inside the bot and never sent to players.
- Moderators and the person who added a map can delete it.

The bot keeps the original file and also divides it into lossless tiles and zoom levels. Together this takes about 2.5 times the size of the original file.

## AI

Everyone may ask, only administrators give orders. The bot recognizes by the Discord ID who is writing. It never asks the AI by itself: every request starts with a click.

**Setup (operator).** Stop the bot and enter the provider. The command asks for vault passphrase, address, model and key, tests the connection with a short question and saves everything encrypted in `ai.toml`:

```bash
westmarch ai setup
```

| Provider | Address |
|---|---|
| Anthropic | `https://api.anthropic.com/v1` |
| OpenAI | `https://api.openai.com/v1` |
| Google Gemini | `https://generativelanguage.googleapis.com/v1beta/openai` |
| OpenRouter | `https://openrouter.ai/api/v1` |
| Ollama on the same computer | `http://localhost:11434/v1` |
| Others that speak the protocol of OpenAI | address up to `/chat/completions` |

The provider tells you the name of the model. Key and costs are up to the operator; a subscription for a chat app usually contains no key. Then start the bot and switch on the AI in the **Settings**. `westmarch ai remove` deletes provider and key.

**Asking.** `/westmarch` → **AI** → **Ask a question**. The AI receives published rules, open and running quests, the person's own characters, visible offers of the shop and public campaign entries. Hidden warnings, applications, notes and drafts stay in the bot, and so do names and IDs from Discord. An answer is always only text and cannot change anything. Every question stands alone; the AI does not know earlier ones.

**Orders.** Administrators only, in Discord or on the website in the local network. The AI turns the text into a proposal, which is shown completely. Only **Carry it out** changes something; the proposal is valid for 15 minutes and only once. Possible are:

- creating a rule or a quest as a draft,
- adding items to the catalogue, for example from a pasted list, and offering them in the shop,
- switching features on and off,
- installing a module from GitHub. Address and SHA-256 checksum have to be in the order. The module stays off until you have seen under **Manage modules** what it may do.

The AI cannot change rights, currencies, accounts or XP.

**Limits.** 20 requests per person and 200 for everyone per day (UTC), orders count too. Change them under **AI** → **Limits**.

Good to know:

- The questions and the data named above go to the provider, whose terms apply. If you do not want that, use a model on a computer of your own. A Raspberry Pi is usually too slow for it, but a stronger computer in the home network works too: `http://192.168.…:11434/v1`.
- If not all data fits into the question, the bot chooses what fits best and tells the AI that something is missing. Models on an own computer need room for about 8000 tokens of input; without a large graphics card, Ollama allows only 4000, so start it like this: `OLLAMA_CONTEXT_LENGTH=16000 ollama serve`.
- An answer may take five minutes. On the website on the internet, the connection ends after 90 seconds without an answer.

## Backup and move

**Automatic.** Under **Settings** → optional features, choose "Automatic backups", or do so during setup. The bot then makes a backup every day while running and keeps the newest 14. Administrators change frequency and number under `/westmarch` → **Backups**, which also has **Back up now**. If a backup does not work, it says so there and in the channel for moderators, if one is chosen.

A backup contains community data, maps, modules and the configuration. Map images are stored only once, no matter how many backups there are, so they need as much space again as the folder `maps`.

**On another disk.** Without further steps, backups are in the folder `backups` in the data directory. That helps after a mistake, but not if the SD card breaks. A USB stick is better:

1. Mount the stick permanently and create a folder on it, for example `/media/usb/westmarch`. The bot does not create this folder itself on purpose, so that nothing ends up on the SD card while the stick is missing.
2. Tell the bot about the folder with the environment variable `WESTMARCH_BACKUP_DIR`. When started automatically, the line `WESTMARCH_BACKUP_DIR=/media/usb/westmarch` belongs in `/etc/westmarch.env`, and the folder is added after `ReadWritePaths=` in `westmarch.service`. With a minus in front (`-/media/usb/westmarch`), the bot also starts without the stick.

**Restoring.** Stop the bot, then:

```bash
westmarch data restore                        # shows the available backups
westmarch data restore 2026-12-27_03-00-00    # time in UTC
```

The bot backs up the current state first, so that you can go back again. Token, passphrase and modules stay as they are. If the backups are elsewhere, `WESTMARCH_BACKUP_DIR` must be set in the terminal too; instead of the name, the path to the folder of a backup also works.

**On a new device.** Run `westmarch init` and then `westmarch data restore` with the path of the backup. Here token, modules and AI provider come along too; the old passphrase applies. Stop the bot on the old device first.

If `westmarch.redb` can no longer be opened although the bot is stopped, rename the file and then restore the backup.

**By hand.** With the bot stopped:

```bash
westmarch data backup                    # like the automatic backup
westmarch data export backup.jsonl       # only the community data, without images
westmarch data import backup.jsonl       # only into an instance without data
westmarch data check-maps                # compare map images with their checksums
```

Exports and backups contain personal data as readable text, so keep them protected. Token, AI key and the address of a database server are only encrypted in backups, and not in an export at all.

## Try things out safely

A copy of the bot on a test server shows what a setting does, without the community noticing anything.

1. Create a test server of your own in Discord and invite the same bot. If it is not there yet, the next step shows the link.
2. Stop the bot and make the copy. The command asks for the passphrase and the ID of the test server:

   ```bash
   westmarch test-copy westmarch-test
   ```

3. Start the bot again, and next to it the copy: `westmarch --data-dir westmarch-test run`. The same passphrase applies.

The copy contains characters, quests, accounts, maps, modules and the AI provider. It forgets everything that leads to the real server: channels, roles, rights handed out, published posts, waiting messages, the website on the internet, permitted portals and the settings of modules. It never sends private messages; they appear in the main menu on the test server, which also says that this is a test.

Questions to the AI cost just as much in the copy. When the test is over, stop the copy and delete its folder. A new test needs a new folder.

## Data on a PostgreSQL server

The local file is enough for almost everybody and needs no setup. PostgreSQL is useful if you have a database server anyway, want to back it up from there, or want your own portal to read the data.

1. Create an empty database on the server, and a user who may create tables in it. Every bot needs a database of its own.
2. Stop the bot and [back up](#backup-and-move) the data.
3. Move. The command asks for the vault passphrase and the address, for example `postgresql://westmarch:PASSWORD@db.example.org/westmarch`:

   ```bash
   westmarch data to-postgres
   ```

4. Start the bot again. `westmarch doctor` shows where the data is, and with `--online` it also checks the connection.

The bot copies everything, compares the copy with the original and switches only then. The old file is kept as `westmarch-old-1.redb`. The address with the password is stored encrypted in `database.toml`, with the same passphrase as the token.

- **Back to the file:** `westmarch data to-file`. The copy on the server stays there.
- **New device:** if the data is already on the server, `westmarch data to-postgres --existing` uses it without copying anything.
- **Encryption:** the bot connects to other computers only encrypted and with a checked certificate. If your provider has an authority of its own, name its file with `SSL_CERT_FILE=/path/ca.pem`, also when starting the bot. In your own network, `?sslmode=disable` at the end of the address switches the encryption off.
- **Only one bot:** if a second one starts with the same database, the first one can no longer save anything and says so in the terminal.
- **Server not reachable:** looking at things still works, changing does not. When the server is back, it goes on without a restart.
- **Other programs** may read the table `westmarch_records` (key and JSON), but must not change anything in it while the bot is running, because it does not notice. It contains personal information; for portals, the [interface](portal.md) is usually better, because it checks permissions.
- The images of the maps and the modules stay on the device of the bot.
