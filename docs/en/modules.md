# Build your own modules

[Overview](README.md) · [Deutsch](../de/module.md)

A module adds own pages, buttons, forms and data to the bot, without building the bot again. It is a single file. Two examples show almost everything that is possible: [Notice board](../../modules/examples/notice-board/src/lib.rs) (forms, own data, characters, messages) and [Raffle](../../modules/examples/raffle/src/lib.rs) (currencies, fixed times, public posts, random numbers).

## Your first module in five steps

1. Install [Rust](https://rustup.rs) and add the target for modules: `rustup target add wasm32-unknown-unknown`.
2. Download this repository, copy the folder `modules/examples/notice-board` (for example to `modules/examples/dice`) and add the new folder to `modules/Cargo.toml`. Change the name in its `Cargo.toml`.
3. Change ID, title and description in `module.toml`, and write your module in `src/lib.rs`:

   ```rust
   use westmarch_module::{module, Answer, Page, Request, Style};

   module!("module.toml", answer);

   fn answer(request: Request) -> Result<Answer, String> {
       let text = match request.action.as_str() {
           "wave" => request.t("Hallo zurück!", "Hello to you too!"),
           _ => request.t("Hallo!", "Hello!"),
       };
       let label = request.t("Winken", "Wave");
       Ok(Page::new(text).button("wave", label, Style::Primary).into())
   }
   ```

4. Build it in the folder `modules`: `cargo build --release --target wasm32-unknown-unknown`. The finished file is in `target/wasm32-unknown-unknown/release/` and ends with `.wasm`.
5. Install and enable it:

   ```bash
   sha256sum dice.wasm          # Windows: certutil -hashfile dice.wasm SHA256
   westmarch module install dice.wasm --sha256 <CHECKSUM>
   ```

   Then in Discord: `/westmarch` → "Manage modules" → choose the module → "Allow and enable". The page shows first what the module may do. Afterwards everybody finds it under "Modules".

For a new version, increase the number in `module.toml`, disable the module and run `westmarch module update <ID> <FILE> --sha256 <CHECKSUM>`. The easiest way to share a module is a GitHub release; others install it with `westmarch module download`.

## How a module works

With every click the module starts afresh, gets a request and returns an answer. It remembers nothing between two requests; whatever has to last is stored with `set`.

- **Request:** `action` is the ID of the button, menu or form, and empty for the first page. It also contains the chosen values, filled fields, language, time and the person with their roles (`admin`, `moderator`, `dm`).
- **Answer:** a page, a short message or a form. The same page appears in Discord and on the website.
- **Storing:** All changes are saved together at the end. If the module ends with an error, nothing happens.
- **Checking permissions:** Buttons can be older than the current state. Check for every action again whether the person may do it, not only when showing the button.
- **Errors:** The text of an error appears in the terminal of the bot, not in Discord. Do not put anything into it that users have typed.

## Permissions

Own pages and own data are always allowed. Everything else is listed in `module.toml` under `permissions` and shown to the administrator before enabling.

| Permission | Allows | Function |
|---|---|---|
| `characters` | read approved characters | `characters()` |
| `quests` | read quests that the user may see | `quests()` |
| `messages` | send private messages, headed by the title of the module | `send(…)` |
| `posts` | write publicly, only in the channel that an administrator chooses for the module | `post(…)` |
| `economy` | read currencies and items, and what the user owns | `currencies()`, `items()`, `goods(…)` |
| `goods` | give currencies and items, and take them from the user | `give(…)`, `take(…)` |
| `timers` | work on its own at certain times | `set_timer(…)`, `remove_timer(…)` |
| `beyond` | load from D&D Beyond | `Load::new(…)` |
| `website` | exchange data with the website or database that an administrator enters for the module | `Load::new(…)` |

Random numbers (`random`) are always allowed. Files, other addresses in the network, token, settings, other modules and handing out permissions are out of reach for modules.

An administrator chooses channel and website under "Manage modules" → module → "Settings".

### Currencies and items

- A module can give to everybody, but take only from the person who has just clicked. `take` answers `false` if they do not have enough.
- Show the price before somebody pays, and check on the click whether it is still right. The raffle shows how.
- Amounts are whole numbers of the smallest unit: with two decimals, `1250` means 12.5. `Currency::format` writes them correctly.
- If something belongs to the character (`Scope::Character`), the call needs its number. Every change appears in the history with the title of the module.
- If "economy" or "shop" is switched off on the server, the call ends with an error.

### Fixed times

`set_timer("draw", time)` starts the module once at this time, accurate to about half a minute and after one minute at the earliest. The request then contains `timer = true`, and there is no person: nobody can pay, and nobody sees the answer. To repeat something, set the timer again while working on it. Check `request.timer`, so that nobody triggers the same action with a click. After an error, the bot tries again one hour later. If the bot or the module was switched off, it catches up.

### Loading from the internet

The module answers with `Load` and is asked again afterwards. `request.reply` contains status and text:

```rust
"load" => Ok(Load::new("scores?level=3", "loaded").into()),
"loaded" => match request.reply {
    Some(reply) if reply.status == 200 => Ok(Page::new(reply.text).into()),
    _ => Ok(Answer::Message("The website does not answer.".into())),
},
```

- **Own website or database:** a path below the entered address. `send` adds JSON (POST), `key` a password as `Authorization: Bearer`. HTTPS is required; only `localhost` works without encryption.
- **D&D Beyond:** a complete address below `https://character-service.dndbeyond.com/character/v5/character/`, `https://dndbeyond.com` or `https://www.dndbeyond.com`. Only when somebody asks for it with a click, and only for reading. Do not load anything in advance.
- Afterwards the module can show a page or a message, but no form. What it stored before loading stays stored.
- The first page cannot load anything; offer a button there.

## Limits

| | At most |
|---|---|
| Module file | 8 MiB |
| Page | 3 menus with 25 entries each, 5 buttons |
| Form | 5 fields |
| ID of a button, menu, form or field | 40 characters |
| Stored key and value | 100 characters and 64 KiB |
| All data of a module | 16 MiB |
| Memory and time per request | 32 MiB and 2 seconds |
| Calls to the bot and messages per request | 1000 and 20 |
| Public posts per request | 3 with 1800 characters each |
| Timers of a module | 25 |
| Loading | 4 MiB and 10 seconds, three times in a row |

When a module is removed, its data is kept and available again after a new installation. It is part of the export of the community data.

## Without Rust: the interface

Every language that produces WebAssembly without WASI works. The file needs:

- a custom section named `westmarch` with the content of `module.toml`,
- the exports `memory`, `alloc(length: i32) -> i32` and `handle(place: i32, length: i32) -> i64`,
- at most one import: `westmarch.call(place: i32, length: i32) -> i64`.

All texts are JSON in UTF-8. A result of the type `i64` contains the place in the upper and the length in the lower 32 bits.

```json
{"action":"open","values":["7"],"fields":{},"language":"en","time":1798400000,
 "person":{"id":"123","admin":false,"moderator":false,"dm":true},
 "reply":null,"timer":false}
```

`handle` answers in one of these four forms:

```json
{"page":{"text":"**Hello**","buttons":[{"id":"a","label":"A","style":"primary"}],
         "menus":[{"id":"m","label":"Choose","options":[{"value":"1","label":"One"}]}]}}
{"message":"Saved."}
{"form":{"id":"f","title":"New","fields":[{"id":"t","label":"Title","long":false,"optional":false}]}}
{"load":{"address":"scores","action":"loaded","body":{"level":3},"key":"…"}}
```

Questions to the bot through `call`; the reply is `{"ok":…}` or `{"error":"…"}`:

```json
{"call":"get","key":"note/1"}
{"call":"set","key":"note/1","value":{"text":"Hello"}}
{"call":"list","prefix":"note/"}
{"call":"characters"}
{"call":"quests"}
{"call":"send","user":"123","text":"Hello"}
{"call":"currencies"}
{"call":"items"}
{"call":"goods","character":7}
{"call":"give","user":"123","character":null,"good":{"currency":1},"amount":5,"note":"Prize"}
{"call":"take","character":null,"good":{"item":2},"amount":1,"note":"Ticket"}
{"call":"post","text":"Hello"}
{"call":"timer","action":"draw","time":1798400000}
{"call":"random","limit":20}
{"call":"fail","text":"Ends without saving"}
```

`set` with `null` deletes, and so does `timer` without a time. After loading, `reply` is for example `{"status":200,"text":"…"}`; status 0 means that nobody answered. The meaning of the fields is described in the [SDK](../../modules/sdk/src/lib.rs).
