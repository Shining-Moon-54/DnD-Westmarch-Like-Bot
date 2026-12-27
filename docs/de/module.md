# Eigene Module bauen

[Übersicht](README.md) · [English](../en/modules.md)

Ein Modul ergänzt den Bot um eigene Seiten, Knöpfe, Formulare und Daten, ohne dass der Bot neu gebaut wird. Es besteht aus einer einzigen Datei. Zwei Beispiele zeigen fast alles, was möglich ist: [Schwarzes Brett](../../modules/examples/notice-board/src/lib.rs) (Formulare, eigene Daten, Charaktere, Nachrichten) und [Tombola](../../modules/examples/raffle/src/lib.rs) (Währungen, feste Zeiten, öffentliche Beiträge, Zufall).

## In fünf Schritten zum ersten Modul

1. [Rust](https://rustup.rs) installieren und das Ziel für Module ergänzen: `rustup target add wasm32-unknown-unknown`.
2. Dieses Repository herunterladen, den Ordner `modules/examples/notice-board` kopieren (zum Beispiel nach `modules/examples/wuerfel`) und den neuen Ordner in `modules/Cargo.toml` eintragen. In seiner `Cargo.toml` den Namen ändern.
3. In `module.toml` ID, Titel und Beschreibung anpassen und in `src/lib.rs` das eigene Modul schreiben:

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

4. Im Ordner `modules` bauen: `cargo build --release --target wasm32-unknown-unknown`. Die fertige Datei liegt in `target/wasm32-unknown-unknown/release/` und endet auf `.wasm`.
5. Installieren und einschalten:

   ```bash
   sha256sum wuerfel.wasm          # Windows: certutil -hashfile wuerfel.wasm SHA256
   westmarch module install wuerfel.wasm --sha256 <PRUEFSUMME>
   ```

   Danach in Discord `/westmarch` → „Module verwalten“ → Modul wählen → „Erlauben und einschalten“. Dort steht vorher, was das Modul darf. Alle finden es anschließend unter „Module“.

Für eine neue Version die Nummer in `module.toml` erhöhen, das Modul ausschalten und `westmarch module update <ID> <DATEI> --sha256 <PRUEFSUMME>` ausführen. Weitergeben lässt sich ein Modul am einfachsten als GitHub Release; andere installieren es mit `westmarch module download`.

## Wie ein Modul arbeitet

Bei jedem Klick startet das Modul frisch, bekommt eine Anfrage und gibt eine Antwort zurück. Zwischen zwei Anfragen merkt es sich nichts; was bleiben soll, speichert es mit `set`.

- **Anfrage:** `action` ist die ID des Knopfes, Menüs oder Formulars und auf der ersten Seite leer. Dazu kommen die gewählten Werte, ausgefüllte Felder, Sprache, Uhrzeit und die Person mit ihren Rollen (`admin`, `moderator`, `dm`).
- **Antwort:** eine Seite, eine kurze Nachricht oder ein Formular. Dieselbe Seite erscheint in Discord und auf der Webseite.
- **Speichern:** Alle Änderungen werden am Ende zusammen gespeichert. Endet das Modul mit einem Fehler, passiert nichts.
- **Rechte prüfen:** Knöpfe können älter sein als der aktuelle Stand. Deshalb bei jeder Aktion erneut prüfen, ob die Person das darf, nicht nur beim Anzeigen.
- **Fehler:** Der Text eines Fehlers erscheint im Terminal des Bots, nicht in Discord. Keine Eingaben von Benutzern hineinschreiben.

## Berechtigungen

Eigene Seiten und eigene Daten sind immer erlaubt. Alles andere steht in `module.toml` unter `permissions` und wird dem Administrator vor dem Einschalten angezeigt.

| Berechtigung | Erlaubt | Funktion |
|---|---|---|
| `characters` | freigegebene Charaktere lesen | `characters()` |
| `quests` | Quests lesen, die der Benutzer sehen darf | `quests()` |
| `messages` | private Nachrichten verschicken, mit dem Titel des Moduls darüber | `send(…)` |
| `posts` | öffentlich schreiben, nur in dem Kanal, den ein Administrator für das Modul wählt | `post(…)` |
| `economy` | Währungen und Gegenstände lesen, dazu den Besitz des Benutzers | `currencies()`, `items()`, `goods(…)` |
| `goods` | Währungen und Gegenstände vergeben und dem Benutzer abziehen | `give(…)`, `take(…)` |
| `timers` | zu bestimmten Zeiten von selbst arbeiten | `set_timer(…)`, `remove_timer(…)` |
| `beyond` | von D&D Beyond laden | `Load::new(…)` |
| `website` | Daten mit der Webseite oder Datenbank austauschen, die ein Administrator für das Modul einträgt | `Load::new(…)` |

Zufallszahlen (`random`) sind immer erlaubt. Dateien, andere Adressen im Netzwerk, Token, Einstellungen, andere Module und das Verteilen von Rechten sind für Module nicht erreichbar.

Kanal und Webseite wählt ein Administrator unter „Module verwalten“ → Modul → „Einstellen“.

### Währungen und Gegenstände

- Ein Modul kann allen etwas geben, aber nur der Person etwas abziehen, die gerade klickt. `take` antwortet mit `false`, wenn es nicht reicht.
- Zeige den Preis, bevor jemand bezahlt, und prüfe beim Klick, ob er noch stimmt. Die Tombola macht das vor.
- Beträge sind ganze Zahlen in der kleinsten Einheit: Bei zwei Nachkommastellen bedeutet `1250` 12,5. `Currency::format` schreibt sie richtig.
- Gehört etwas zum Charakter (`Scope::Character`), braucht der Aufruf dessen Nummer. Jede Änderung steht mit dem Titel des Moduls im Verlauf.
- Ist „economy“ oder „shop“ auf dem Server ausgeschaltet, endet der Aufruf mit einem Fehler.

### Feste Zeiten

`set_timer("draw", zeit)` startet das Modul einmal zu dieser Zeit, auf etwa eine halbe Minute genau und frühestens nach einer Minute. In der Anfrage steht dann `timer = true`, und es gibt keine Person: niemand kann bezahlen, und niemand sieht die Antwort. Wer etwas wiederholen will, stellt den Zeitgeber dabei neu. Prüfe `request.timer`, damit niemand dieselbe Aktion durch einen Klick auslöst. Nach einem Fehler versucht es der Bot eine Stunde später noch einmal. War der Bot oder das Modul ausgeschaltet, holt er es nach.

### Aus dem Internet laden

Das Modul antwortet mit `Load` und wird danach erneut gefragt. In `request.reply` stehen Status und Text:

```rust
"load" => Ok(Load::new("scores?level=3", "loaded").into()),
"loaded" => match request.reply {
    Some(reply) if reply.status == 200 => Ok(Page::new(reply.text).into()),
    _ => Ok(Answer::Message("Die Webseite antwortet nicht.".into())),
},
```

- **Eigene Webseite oder Datenbank:** ein Pfad unterhalb der eingetragenen Adresse. `send` schickt JSON mit (POST), `key` ein Passwort als `Authorization: Bearer`. Erlaubt ist HTTPS, ohne Verschlüsselung nur `localhost`.
- **D&D Beyond:** eine vollständige Adresse unter `https://character-service.dndbeyond.com/character/v5/character/`, `https://dndbeyond.com` oder `https://www.dndbeyond.com`. Nur, wenn jemand es mit einem Klick anstößt, und nur lesend. Lade nichts auf Vorrat.
- Danach kann das Modul eine Seite oder Nachricht zeigen, aber kein Formular. Was es vor dem Laden gespeichert hat, bleibt gespeichert.
- Die erste Seite kann nichts laden; biete dort einen Knopf an.

## Grenzen

| | Höchstens |
|---|---|
| Modul-Datei | 8 MiB |
| Seite | 3 Menüs mit je 25 Einträgen, 5 Knöpfe |
| Formular | 5 Felder |
| ID eines Knopfes, Menüs, Formulars oder Feldes | 40 Zeichen |
| Schlüssel und Wert im Speicher | 100 Zeichen und 64 KiB |
| Alle Daten eines Moduls | 16 MiB |
| Arbeitsspeicher und Zeit je Anfrage | 32 MiB und 2 Sekunden |
| Aufrufe des Bots und Nachrichten je Anfrage | 1000 und 20 |
| Öffentliche Beiträge je Anfrage | 3 mit je 1800 Zeichen |
| Zeitgeber eines Moduls | 25 |
| Laden | 4 MiB und 10 Sekunden, dreimal nacheinander |

Beim Entfernen eines Moduls bleiben seine Daten erhalten und sind nach einer neuen Installation wieder da. Sie sind im Export der Gemeinschaftsdaten enthalten.

## Ohne Rust: die Schnittstelle

Jede Sprache, die WebAssembly ohne WASI erzeugt, funktioniert. Die Datei braucht:

- einen eigenen Abschnitt (custom section) namens `westmarch` mit dem Inhalt von `module.toml`,
- die Exporte `memory`, `alloc(länge: i32) -> i32` und `handle(stelle: i32, länge: i32) -> i64`,
- höchstens einen Import: `westmarch.call(stelle: i32, länge: i32) -> i64`.

Alle Texte sind JSON in UTF-8. Ein Ergebnis vom Typ `i64` enthält oben die Stelle und in den unteren 32 Bit die Länge.

```json
{"action":"open","values":["7"],"fields":{},"language":"de","time":1798400000,
 "person":{"id":"123","admin":false,"moderator":false,"dm":true},
 "reply":null,"timer":false}
```

`handle` antwortet mit einer dieser vier Formen:

```json
{"page":{"text":"**Hallo**","buttons":[{"id":"a","label":"A","style":"primary"}],
         "menus":[{"id":"m","label":"Wähle","options":[{"value":"1","label":"Eins"}]}]}}
{"message":"Gespeichert."}
{"form":{"id":"f","title":"Neu","fields":[{"id":"t","label":"Titel","long":false,"optional":false}]}}
{"load":{"address":"scores","action":"loaded","body":{"level":3},"key":"…"}}
```

Fragen an den Bot über `call`; die Antwort ist `{"ok":…}` oder `{"error":"…"}`:

```json
{"call":"get","key":"note/1"}
{"call":"set","key":"note/1","value":{"text":"Hallo"}}
{"call":"list","prefix":"note/"}
{"call":"characters"}
{"call":"quests"}
{"call":"send","user":"123","text":"Hallo"}
{"call":"currencies"}
{"call":"items"}
{"call":"goods","character":7}
{"call":"give","user":"123","character":null,"good":{"currency":1},"amount":5,"note":"Preis"}
{"call":"take","character":null,"good":{"item":2},"amount":1,"note":"Los"}
{"call":"post","text":"Hallo"}
{"call":"timer","action":"draw","time":1798400000}
{"call":"random","limit":20}
{"call":"fail","text":"Endet ohne zu speichern"}
```

`set` mit `null` löscht, ebenso `timer` ohne Zeit. `reply` ist nach dem Laden zum Beispiel `{"status":200,"text":"…"}`; Status 0 heißt, dass niemand geantwortet hat. Was die Felder bedeuten, steht im [Baukasten](../../modules/sdk/src/lib.rs).
