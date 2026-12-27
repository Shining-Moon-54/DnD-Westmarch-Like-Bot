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

Für Plugins ist eine eingeschränkte, versionierte WebAssembly-Schnittstelle ein Kandidat. Plugin-Code darf nicht beliebig Dateien, Geheimnisse oder Netzwerkzugänge lesen. Rechte werden einzeln erteilt. Die endgültige Technik ist offen.

Netzwerkzugriff laufender Module (verbindlich): Nur die folgenden Ziele sind erlaubt, alles andere wird vom Core abgelehnt.

| Ziel | Erlaubt |
|---|---|
| D&D Beyond Character Service | nur `https://character-service.dndbeyond.com/character/v5/character/*` |
| D&D Beyond | `https://dndbeyond.com`, `https://www.dndbeyond.com` |
| Discord | nur über den Core, nie mit direktem Zugriff auf den Bot-Token |
| Eigene Website und eigene Datenbank | nur die vom Betreiber eingetragenen Adressen |

Der Core führt die Anfragen selbst aus und prüft Protokoll (HTTPS), vollständigen Hostnamen und Pfad, auch nach jeder Weiterleitung. Module können die Liste nicht erweitern. Die technische Freigabe ersetzt nicht die Erlaubnis des Anbieters, siehe [Workflows](workflows.md). Heutige Module (API 1) sind reine Daten und können gar nicht kommunizieren. Davon getrennt ist die Installation: Der Betreiber lädt Modulpakete ausschließlich von GitHub oder installiert sie aus einer lokalen Datei.

## Module mit eigenem Code (Plan)

Jeder soll Module mit eigenen Funktionen ergänzen können, ohne den Bot neu zu bauen. Geplant sind WebAssembly-Dateien, die der Bot beim Start lädt und abgeschottet ausführt. Ein Modul kann nur, was der Core ihm anbietet und ein Administrator freigegeben hat; feste Administratorrechte gehören nie dazu.

Gemessen mit derselben Shopseite, einmal eingebaut und einmal als Modul mit `wasmtime` 52 (Linux x86_64, nicht auf einem Raspberry Pi):

| | Eingebaut | Als Modul |
|---|---|---|
| 25 Angebote | 0,012 ms | 0,042 ms |
| 200 Angebote | 0,057 ms | 0,196 ms |
| Laden beim Start | – | 75 ms |
| Arbeitsspeicher | – | etwa 10 MB mehr |

Der Interpreter `wasmi` braucht weniger Speicher, ist aber bei derselben Seite rund siebenmal langsamer als `wasmtime` (0,31 und 1,55 ms).

## Öffentliche Datenverträge (Entwurf)

- Stabile IDs für Nutzer, Charaktere, Quests, Kampagnen, Einträge, Regeln, Karten, Prüfvorgänge und externe Referenzen.
- DTOs mit versionierten JSON-Schemas; Datum/Zeit in UTC und Anzeige in lokaler Zeitzone.
- Lesbare und dokumentierte Namen. Vorgesehen: `users`, `characters`, `quests`, `quest_participants`, `quest_rewards`, `campaigns`, `currencies`, `wallets`, `reward_policies`, `exchange_rules`, `transactions`, `ledger_entries`, `item_definitions`, `inventory_entries`, `shop_offers`, `character_slot_entitlements`, `trade_offers`, `auction_listings`, `auction_bids`, `escrow_reservations`, `rules`, `reviews`, `maps`, `map_tiles`, `discord_resources`, `audit_logs`, `schema_migrations`.
- Konto- und Charakterguthaben, eigenständige DM-XP-Guthaben, versionierte Umtausch- und Preisregeln, Shopkäufe, Handel und Auktionsreservierungen verwenden gemeinsame transaktionssichere Buchungen und dokumentierte Eigentümer-IDs. Keine doppelte Auszahlung, keine Doppelverwendung reservierter Güter. Details: [Wirtschaft](wirtschaft.md).
- XP-Buchungen und Levelaufstiegsanfragen getrennt speichern; bestätigter Level, verfügbarer XP-Saldo, Regelversion und ggf. offene Aufstiegsanfrage. Nur ausdrückliche Spieleraktion startet eine Prüfung; Fortschrittsanzeige ist rein lesend.
- Dokumentation: OpenAPI, JSON-Schemas, Datenwörterbuch und Beziehungsdiagramme; geschützter DB-Inspektor bzw. Export für Administratoren.
- Beispiele für API-Ressourcen: `/api/v1/characters`, `/api/v1/quests`, `/api/v1/campaigns`, `/api/v1/public/rules`, `/api/v1/maps/{id}/tiles`, `/api/v1/auth/token`. Noch keine tatsächlich verfügbaren Endpunkte.
- Serverseitige Rollenprüfung für jede Aktion. Keine bloße UI-Sperre. Private Trigger und Geheimnisse sind von öffentlichen APIs, Logs und KI-Kontext ausgeschlossen.

## Technische Kandidaten

| Zweck | Kandidat |
|---|---|
| Asynchroner Runtime / Discord | Tokio / Twilight |
| HTTP API / JSON | Axum / Serde |
| PostgreSQL / HTTP-Client | SQLx / Reqwest |
| Eingebettete Nicht-SQL-Datenbank | redb (umgesetzt) |
| Konfiguration / Protokolle | TOML / Tracing |
| Weboberfläche / Karten | Vanilla JS / OpenSeadragon |
| Zugangsdaten | Betriebssystem-Keyring, sichere Dienstzugangsdaten |

Bibliotheken, Lizenzkompatibilität, ARMv7/x86-Unterstützung und Performance sind vor Festlegung durch Builds und Tests zu bestätigen.

Referenzen: [Twilight](https://twilight.rs/), [redb](https://docs.rs/redb/), [Rust target support](https://doc.rust-lang.org/rustc/platform-support.html), [OpenSeadragon](https://openseadragon.github.io/).
