# Architektur

[Übersicht](README.md) · [English](../en/architecture.md)

## Ein Kern, getrennte Oberflächen

```mermaid
flowchart TD
  D[Discord Gateway / REST] --> C[Application Core]
  W[Optionales HTML5-Portal] --> A[Optionale HTTP REST API]
  A --> C
  SUI[Lokaler Setup-Webserver] --> C
  C --> M[Aktive Module und Berechtigungen]
  M --> S[Speicherabstraktion]
  S --> L[Lokale eingebettete Datenbank]
  S --> P[PostgreSQL]
  M --> B[Medienspeicher: lokal / S3]
  M --> I[Optionale KI-Adapter]
```

Der Discord-Adapter kann im selben Prozess direkt die internen Anwendungsfälle aufrufen. Das optionale Webportal nutzt HTTPS und JSON; weder Bot-Token noch DB-Zugangsdaten werden an das öffentliche Frontend ausgeliefert. Der lokale Setup-Webserver ist ein separater temporärer Core-Endpunkt mit eigener Ersteinrichtungs-Authentifizierung und geschützter Zugangsdaten-Eingabe, unabhängig vom optionalen Webportal oder Discord-Login. Er kann separat beendet werden. Bei getrenntem Backend wird die Dienstverbindung authentifiziert. Eine kanonische Geschäftslogik entscheidet über Berechtigungen, Validierung und Buchungen.

Beispiel: Discord `/quest complete` und der entsprechende Webdialog rufen denselben Use Case auf. Ein Abschluss erzeugt in einer Transaktion die Belohnungen und ausstehende interne Synchronisationsaufträge. Wiederholte Anfragen dürfen nicht doppelt auszahlen. Forum und Benachrichtigungen werden anschließend zuverlässig aktualisiert.

## Geplante Repository-Struktur

```text
apps/westmarch/       Kommandostart und Zusammenstellung
crates/core/          Domäne, Anwendungsfälle und Modulmanager
crates/discord/       Gateway, REST, Interaktionen und Ressourcen
crates/api/           REST/OpenAPI, Authentifizierung
crates/setup/         Lokaler Einrichtungsserver und CLI
crates/storage/       Gemeinsamer Vertrag, lokale/Postgres-Adapter
crates/media/         Dateiformate und Medienspeicher
crates/plugins/       Erweiterungsschnittstelle
modules/              Eigenständige fachliche Module
web/                  Installierbare statische HTML5-Dateien
config/               Öffentliche Beispielkonfigurationen
migrations/           Versionierte Adapterschemata
locales/              de und en
docs/                 Zweisprachige Markdown-Dokumentation
tests/                Integrations-, Vertrags- und Plattformtests
```

Der ausführbare Alpha-Cargo-Workspace enthält zunächst `apps/westmarch` und `crates/core`; die übrigen Ordner beschreiben das Soll-Layout. Siehe [Alpha](alpha.md). Jedes Modul dokumentiert Zweck, Konfiguration, Rechte, Abhängigkeiten, API und Tests in einer README.

## Schnittstellen und Modulzyklus

Module beschreiben Fähigkeiten, Befehle, Webmenüpunkte, Rechte, Schema-Versionen und Abhängigkeiten. Bei Aktivierung: Vorschau, Berechtigungsprüfung, explizite Zustimmung zu Abhängigkeiten, Migration, Registrierung. Bei Deaktivierung: Aufgaben beenden, Befehle/API-Routen entfernen, Daten erhalten. Keine versteckte automatische Aktivierung. Abhängigkeiten werden in Pflicht- und optionale Integration unterteilt.

Module mit eigenem Code laufen als WebAssembly abgeschottet und lesen weder Dateien noch Geheimnisse oder das Netzwerk; siehe [unten](#module-mit-eigenem-code).

Netzwerkzugriff laufender Module (verbindlich): Nur die folgenden Ziele sind erlaubt, alles andere wird vom Core abgelehnt.

| Ziel | Erlaubt |
|---|---|
| D&D Beyond Character Service | nur `https://character-service.dndbeyond.com/character/v5/character/*` |
| D&D Beyond | `https://dndbeyond.com`, `https://www.dndbeyond.com` |
| Discord | nur über den Core, nie mit direktem Zugriff auf den Bot-Token |
| Eigene Website und eigene Datenbank | nur die vom Betreiber eingetragenen Adressen |

Der Bot führt die Anfragen selbst aus (`discord/module_work.rs`) und prüft Protokoll (HTTPS; ohne Verschlüsselung nur auf demselben Computer), vollständigen Hostnamen und Pfad, auch nach jeder Weiterleitung. Module können die Liste nicht erweitern. Die technische Freigabe ersetzt nicht die Erlaubnis des Anbieters, siehe [Workflows](workflows.md). Module mit eigenem Code brauchen dafür eine [Berechtigung](module.md#aus-dem-internet-laden), D&D Beyond erreichen sie nur durch einen Klick und nur lesend. Panels sind reine Daten. Davon getrennt ist die Installation: Der Betreiber lädt Modulpakete ausschließlich von GitHub oder installiert sie aus einer lokalen Datei; Administratoren können das Laden von GitHub auch als [Befehl an die KI](gemeinschaft.md#ki) geben.

Der Bot selbst spricht außerdem mit [Let's Encrypt](gemeinschaft.md#webseite-für-spieler), aber nur, wenn ein Administrator eine Domain für die Webseite eingetragen hat. GitHub fragt er nur bei `westmarch update`, oder einmal am Tag nach neuen Versionen, wenn der Hinweis darauf eingeschaltet ist.

Mit dem [KI-Anbieter](gemeinschaft.md#ki) spricht er nur, wenn der Betreiber einen eingerichtet hat und eine Person etwas fragt (`apps/westmarch/src/ai.rs`), ohne Weiterleitungen und außerhalb des eigenen Netzwerks nur mit HTTPS. Module erreichen die KI nicht. Fragen und Befehle sind getrennte Wege im Code (`crates/core/src/ai.rs`): Aus der Antwort auf eine Frage wird nie ein Befehl, und Befehle kommen aus einer festen Liste, die ein Administrator bestätigt.

## Module mit eigenem Code

Jeder kann Module mit eigenen Funktionen [bauen](module.md) und ergänzen, ohne den Bot neu zu bauen. Ein Modul ist eine WebAssembly-Datei, die der Bot beim Start übersetzt und mit `wasmtime` abgeschottet ausführt (`crates/core/src/programs.rs`). Es kann nur, was der Core ihm anbietet und ein Administrator beim Einschalten freigegeben hat; feste Administratorrechte gehören nie dazu.

- Vor jedem Start prüft der Bot die Prüfsumme der Datei. Jede Anfrage beginnt mit frischem Speicher und hat Grenzen für Befehle, Zeit und Arbeitsspeicher.
- Änderungen werden gesammelt und erst am Ende in einer Transaktion gespeichert. Anfragen an dasselbe Modul laufen nacheinander, damit keine Änderung verloren geht.
- Die Schnittstelle hat eine eigene Versionsnummer (`core_api = 2`), damit Panels (`core_api = 1`) gültig bleiben.

Gemessen mit `wasmtime` 52 auf Linux x86_64, nicht auf einem Raspberry Pi: Eine Seite des Beispielmoduls mit 20 Zetteln dauert 0,12 ms, das Übersetzen beim Start 180 ms, dazu kommen etwa 12 MB Arbeitsspeicher. Das Programm wächst von 15,6 auf 24,3 MB. Zum Vergleich dieselbe Shopseite mit 25 Angeboten: eingebaut 0,012 ms, als Modul 0,042 ms.

Der Interpreter `wasmi` braucht weniger Speicher, ist aber bei derselben Seite rund siebenmal langsamer als `wasmtime` (0,31 und 1,55 ms).

## Öffentliche Datenverträge (Entwurf)

- Stabile IDs für Nutzer, Charaktere, Quests, Kampagnen, Einträge, Regeln, Karten, Prüfvorgänge und externe Referenzen.
- DTOs mit versionierten JSON-Schemas; Datum/Zeit in UTC und Anzeige in lokaler Zeitzone.
- Lesbare und dokumentierte Namen. Vorgesehen: `users`, `characters`, `quests`, `quest_participants`, `quest_rewards`, `campaigns`, `currencies`, `wallets`, `reward_policies`, `exchange_rules`, `transactions`, `ledger_entries`, `item_definitions`, `inventory_entries`, `shop_offers`, `character_slot_entitlements`, `trade_offers`, `auction_listings`, `auction_bids`, `escrow_reservations`, `rules`, `reviews`, `maps`, `map_tiles`, `discord_resources`, `audit_logs`, `schema_migrations`.
- Konto- und Charakterguthaben, eigenständige DM-XP-Guthaben, versionierte Umtausch- und Preisregeln, Shopkäufe, Handel und Auktionsreservierungen verwenden gemeinsame transaktionssichere Buchungen und dokumentierte Eigentümer-IDs. Keine doppelte Auszahlung, keine Doppelverwendung reservierter Güter. Details: [Wirtschaft](wirtschaft.md).
- XP-Buchungen und Levelaufstiegsanfragen getrennt speichern; bestätigter Level, verfügbarer XP-Saldo, Regelversion und ggf. offene Aufstiegsanfrage. Nur ausdrückliche Spieleraktion startet eine Prüfung; Fortschrittsanzeige ist rein lesend.
- Dokumentation: OpenAPI, JSON-Schemas, Datenwörterbuch und Beziehungsdiagramme; geschützter DB-Inspektor bzw. Export für Administratoren.
- Schnittstelle für eigene Portale: siehe [Ein eigenes Portal bauen](portal.md). Geplant sind weitere Daten, zum Beispiel Kampagnen und Karten.
- Serverseitige Rollenprüfung für jede Aktion. Keine bloße UI-Sperre. Private Trigger und Geheimnisse sind von öffentlichen APIs, Logs und KI-Kontext ausgeschlossen.

## Technische Kandidaten

| Zweck | Kandidat |
|---|---|
| Asynchroner Runtime / Discord | Tokio / Twilight |
| HTTP API / JSON | Axum / Serde |
| PostgreSQL / HTTP-Client | postgres mit rustls / Reqwest |
| Eingebettete Nicht-SQL-Datenbank | redb (umgesetzt) |
| Konfiguration / Protokolle | TOML / Tracing |
| Weboberfläche / Karten | Vanilla JS / OpenSeadragon |
| Zugangsdaten | Betriebssystem-Keyring, sichere Dienstzugangsdaten |

Bibliotheken, Lizenzkompatibilität, ARMv7/x86-Unterstützung und Performance sind vor Festlegung durch Builds und Tests zu bestätigen.

Referenzen: [Twilight](https://twilight.rs/), [redb](https://docs.rs/redb/), [Rust target support](https://doc.rust-lang.org/rustc/platform-support.html), [OpenSeadragon](https://openseadragon.github.io/).
