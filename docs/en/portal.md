# Build your own portal

[Overview](README.md) · [Deutsch](../de/portal.md)

A portal is a website of your own that works with the data of the bot. You can design it freely and host it wherever you like. The bot answers its requests through an interface (API) with JSON. Nothing has to be installed at the web host; a single HTML file is enough. A working one is [web/example/index.html](../../web/example/index.html).

## Set it up

1. The bot has to be reachable from the internet: [put the website for players on the internet](community.md#put-it-on-the-internet).
2. Copy the example, enter the domain of your bot at `BOT`, and put it on a web host with HTTPS.
3. An administrator allows the address: in Discord **Website** → **Website settings** → **Portals of others**, one address per line, for example `https://portal.example.org`. At most ten are possible.

For trying it out, `http://localhost:3000` (any port) can be allowed as well. Remove it afterwards.

**Allow only portals you trust.** Whoever signs in there lets the portal act in their name. Players see the allowed addresses in Discord. If an address is removed, all of its sessions stop working at once. Administrators have no special rights there, as everywhere on the internet; the rights of roles apply.

The visible link to the original project is part of the [license](../licensing.md), also for own portals.

## Sign in

People get a code in Discord (`/westmarch` → **Website** → **Code for signing in**) and enter it in the portal:

```http
POST https://westmarch.example.org/api/v1/login
Origin: https://portal.example.org
Content-Type: application/json

{"code":"ABCD-EFGH"}
```

```json
{"name":"Alex","admin":false,"token":"6f1c…"}
```

Send the token with every further request: `Authorization: Bearer 6f1c…`. It ends after 24 hours without use, after seven days at the latest, and when the bot restarts; the answer is then `401`. Treat it like a password.

Browsers add `Origin` by themselves. A server program has to send the allowed address in this header itself. Wrong codes are limited per IP address (ten in ten minutes), so for many people it is better if the browser of the visitor asks the bot directly.

## Requests

All addresses start with `/api/v1/`. Times are seconds since 1970. IDs of people are texts, because JavaScript cannot hold such large numbers.

| Request | Answer |
|---|---|
| `GET info` | `language`, `version`, `project`; without signing in |
| `GET me` | `name`, `admin` |
| `GET characters` | own characters: `id`, `player`, `name`, `classes`, `level`, `status`, `xp` |
| `GET quests` | current quests that the person may see: `id`, `dm`, `status`, `title`, `description`, `start`, `minutes`, `max_players` |
| `GET rules` | published rules: `id`, `category`, `title`, `text`, `version`, `time` |
| `GET people?search=al` | up to 25 people of the server: `id`, `name` |
| `GET people/123` | `name` of a person, or `null` |
| `GET roles` | roles of the server: `id`, `name` |
| `POST page` | any page of the bot, see below |
| `POST upload` | a file for the form that is sent next |
| `POST logout` | ends the session |

If something does not work, the answer has a status from 400 on and usually `{"error":"…"}` with a text for the person. `403` with a wrong code, `404` for features that are switched off, `413` for files that are too large.

## Everything else: the pages of the bot

`POST page` offers every function of the bot, including enabled modules. It returns the same pages as in Discord; the portal only has to draw them. Start with the main menu:

```json
{"id":"wm:home:0:0"}
```

The answer is one of these three forms:

```json
{"page":{"text":"**Hello**","rows":[…],"picture":null}}
{"message":"Saved."}
{"form":{"id":"wm:…","title":"…","fields":[…]}}
```

- `rows` and `fields` contain buttons, menus and input fields in the [format of Discord](https://discord.com/developers/docs/components/reference). Whoever clicks a button sends its `custom_id` as `id`. Menus add `"values":["…"]`, forms add `"fields":{"name":["value"]}`.
- `text` uses the Markdown of Discord. `picture` contains `data` (a complete image address) and `description`.
- For forms with a file: first `POST upload` with the content of the file, then the form with `"file":true`.
- Take the IDs only from answers. They can change with every version; the requests in the table stay.

The website of the bot uses the same interface: [app.js](../../apps/westmarch/src/web/app.js) draws all of these parts and may be copied under the license.
