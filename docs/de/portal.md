# Ein eigenes Portal bauen

[Übersicht](README.md) · [English](../en/portal.md)

Ein Portal ist deine eigene Webseite, die mit den Daten des Bots arbeitet. Du gestaltest sie frei und stellst sie ins Internet, wo du möchtest. Der Bot beantwortet ihre Anfragen über eine Schnittstelle (API) mit JSON. Beim Webhoster muss nichts installiert werden, eine einzige HTML-Datei reicht. Eine fertige ist [web/example/index.html](../../web/example/index.html).

## Einrichten

1. Der Bot muss aus dem Internet erreichbar sein: [Webseite für Spieler ins Internet stellen](gemeinschaft.md#ins-internet-stellen).
2. Das Beispiel kopieren, bei `BOT` die Domain deines Bots eintragen und die Datei auf einen Webspace mit HTTPS legen.
3. Ein Administrator erlaubt die Adresse: in Discord **Webseite** → **Einstellungen der Webseite** → **Portale von anderen**, eine Adresse pro Zeile, zum Beispiel `https://portal.example.org`. Höchstens zehn sind möglich.

Zum Ausprobieren lässt sich auch `http://localhost:3000` (beliebiger Port) erlauben. Danach wieder entfernen.

**Nur Portale erlauben, denen du vertraust.** Wer sich dort anmeldet, lässt das Portal in seinem Namen handeln. Spieler sehen die erlaubten Adressen in Discord. Wird eine Adresse entfernt, funktionieren alle Anmeldungen darüber sofort nicht mehr. Administratoren haben dort wie überall im Internet keine besonderen Rechte; Rechte über Rollen gelten.

Der sichtbare Link zum Originalprojekt gehört zur [Lizenz](../licensing.md), auch bei eigenen Portalen.

## Anmelden

Die Person holt sich in Discord einen Code (`/westmarch` → **Webseite** → **Code zum Anmelden**) und gibt ihn im Portal ein:

```http
POST https://westmarch.example.org/api/v1/login
Origin: https://portal.example.org
Content-Type: application/json

{"code":"ABCD-EFGH"}
```

```json
{"name":"Alex","admin":false,"token":"6f1c…"}
```

Das Token bei jeder weiteren Anfrage mitschicken: `Authorization: Bearer 6f1c…`. Es endet nach 24 Stunden ohne Benutzung, spätestens nach sieben Tagen, und bei jedem Neustart des Bots; die Antwort ist dann `401`. Behandle es wie ein Passwort.

Browser ergänzen `Origin` von selbst. Ein Programm auf einem Server muss die erlaubte Adresse in dieser Kopfzeile selbst mitschicken. Falsche Codes sind je IP-Adresse begrenzt (zehn in zehn Minuten). Bei vielen Personen fragt deshalb besser der Browser des Besuchers den Bot direkt.

## Anfragen

Alle Adressen beginnen mit `/api/v1/`. Zeiten sind Sekunden seit 1970. IDs von Personen sind Texte, weil JavaScript so große Zahlen nicht speichern kann.

| Anfrage | Antwort |
|---|---|
| `GET info` | `language`, `version`, `project`; ohne Anmeldung |
| `GET me` | `name`, `admin` |
| `GET characters` | eigene Charaktere: `id`, `player`, `name`, `classes`, `level`, `status`, `xp` |
| `GET quests` | aktuelle Quests, die die Person sehen darf: `id`, `dm`, `status`, `title`, `description`, `start`, `minutes`, `max_players` |
| `GET rules` | veröffentlichte Regeln: `id`, `category`, `title`, `text`, `version`, `time` |
| `GET people?search=al` | bis zu 25 Personen des Servers: `id`, `name` |
| `GET people/123` | `name` einer Person oder `null` |
| `GET roles` | Rollen des Servers: `id`, `name` |
| `POST page` | jede Seite des Bots, siehe unten |
| `POST upload` | eine Datei für das nächste Formular |
| `POST logout` | beendet die Anmeldung |

Klappt etwas nicht, hat die Antwort einen Status ab 400 und meist `{"error":"…"}` mit einem Text für die Person. `403` bei falschem Code, `404` bei ausgeschalteten Funktionen, `413` bei zu großen Dateien.

## Alles Weitere: die Seiten des Bots

`POST page` bietet jede Funktion des Bots, auch eingeschaltete Module. Es liefert dieselben Seiten wie in Discord; das Portal muss sie nur zeichnen. Angefangen wird beim Hauptmenü:

```json
{"id":"wm:home:0:0"}
```

Die Antwort hat eine dieser drei Formen:

```json
{"page":{"text":"**Hallo**","rows":[…],"picture":null}}
{"message":"Gespeichert."}
{"form":{"id":"wm:…","title":"…","fields":[…]}}
```

- `rows` und `fields` enthalten Schaltflächen, Menüs und Eingabefelder im [Format von Discord](https://discord.com/developers/docs/components/reference). Ein Klick auf eine Schaltfläche schickt deren `custom_id` als `id`. Menüs ergänzen `"values":["…"]`, Formulare `"fields":{"name":["Wert"]}`.
- `text` verwendet das Markdown von Discord. `picture` enthält `data` (eine vollständige Bildadresse) und `description`.
- Bei Formularen mit Datei: zuerst `POST upload` mit dem Inhalt der Datei, dann das Formular mit `"file":true`.
- IDs immer aus den Antworten übernehmen. Sie können sich mit jeder Version ändern; die Anfragen aus der Tabelle bleiben.

Die Webseite des Bots benutzt dieselbe Schnittstelle: [app.js](../../apps/westmarch/src/web/app.js) zeichnet alle diese Teile und darf nach der Lizenz übernommen werden.
