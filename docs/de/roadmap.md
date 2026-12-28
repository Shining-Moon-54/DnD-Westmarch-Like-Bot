# Entwicklungsplan

[Übersicht](README.md) · [English](../en/roadmap.md)

**Stand: 26.12.2026, nach 0.1.0-alpha.3.** Umgesetzt sind der [Core](alpha.md) mit CLI, Einrichtungswebseite, Discord-Adapter, Tresor und deklarativer Modulverwaltung sowie [Charaktere, Quests, XP, Regeln, Währungen, Shop, Handel, Kampagnen und Karten](gemeinschaft.md). Die Tabelle nennt Abnahmekriterien; was in den begonnenen Phasen fehlt, steht direkt hier.

Noch offen in den begonnenen Phasen:

- **2 Speicher:** fertig: lokale Datenbank, [PostgreSQL](gemeinschaft.md#daten-auf-einem-postgresql-server), Buchungen, Export und geprüfter Umzug in beide Richtungen.
- **3 Regeln/Charaktere:** Der private Prüfbericht listet alle gespeicherten importierten Einträge mit dem ausschlaggebenden aktuellen Listentreffer. Noch offen: Vergleich eines neuen Imports mit dem zuletzt freigegebenen Stand, Prüfung von Voraussetzungen und versionierten Regel-IDs im Bericht, geschützter Prüfkanal.
- **4 Quests/XP:** individuell einstellbare Nachrichtentexte, einzelne Belohnungen je Spieler, dauerhaft gespeicherte persönliche Grenzen.
- **5 Kampagnen/Wirtschaft:** Preise aus mehreren Währungen, Gegenstände als Questbelohnung, Mengenlimits und Rollen beim Umtausch und Handel, Handel mit mehreren Gütern auf einmal, Import aus Dateien oder über Schnittstellen, Quests mit Voraussetzungen aus der Kampagne.
- **6 Karten:** weitere Bildformate, Kachelgröße als Einstellung, S3-kompatibler Speicher, frei zoombare Ansicht (mit dem Webportal).
- **7 Web:** Die [Webseite für Administratoren](gemeinschaft.md#webseite-für-administratoren) im lokalen Netzwerk und die [Webseite für Spieler](gemeinschaft.md#webseite-für-spieler) mit HTTPS und die [Schnittstelle für eigene Portale](portal.md) sind fertig. Es fehlt die frei zoombare Karte.
- **Module:** [Module mit eigenem Code](module.md) sind fertig. [Rechte](gemeinschaft.md#rechte-verteilen) lassen sich einzeln an Rollen verteilen. Sie können auch Währungen und Gegenstände bewegen, öffentlich schreiben, zu festen Zeiten arbeiten und von den erlaubten Netzwerkzielen laden.
- **8 Betrieb:** Die [KI](gemeinschaft.md#ki) mit Fragen für alle und Befehlen für Administratoren, die [automatischen Sicherungen](gemeinschaft.md#sichern-und-umziehen) und die [Updates](alpha.md#aktualisieren) sind fertig. Den Testmodus gibt es als [Kopie für einen Testserver](gemeinschaft.md#gefahrlos-ausprobieren). Es fehlt der Foundry-Kopiertext.
- **Alle:** Test mit einem echten Discord-Server.

| Phase | Ergebnis / Abnahmekriterien |
|---|---|
| 0 – Grundlagen (erledigt) | Zweisprachige Planung, Repository-Konventionen, MIT-basierte Lizenz mit sichtbarer Namensnennung hinterlegen; offene Annahmen dokumentieren. |
| 1 – Core (Alpha begonnen) | Rust-Workspace, lokale Laufzeit, Erstkonfiguration via CLI und temporärer LAN-Verwaltungswebseite, geschützte Zugangsdaten, Guild-Auswahl, Rechte, Modulregister. Alle optionalen Module aus; Neustart/Setup fortsetzbar; keine doppelten Discord-Ressourcen. |
| 2 – Speicher (erledigt) | Lokaler eingebetteter Adapter und PostgreSQL, automatisches Schema, transaktionssichere Buchungen, neutrale Exporte und geprüfte Migration in beide Richtungen. |
| 3 – Regeln/Charaktere (begonnen) | Regelversionen, Forum-Update, Menü, Import eines autorisierten JSON-Beispiels, vollständiger Review-Post mit menschlicher Entscheidung. Keine automatische Charakterablehnung. |
| 4 – Quests/XP (begonnen) | Anmeldung mit optionaler Admin-Levelprüfung (Minimum/Maximum separat schaltbar) und Abbruch bei Verletzung aktiver Grenzen, Auswahl, Mindestanzahl, private Nachrichten/Emoji, Inhaltswarnungen/geschützte Trigger, konfigurierbare Quest-/Zeit-/Schwierigkeits-XP, separate accountweite DM-Belohnungen und XP-Guthaben, Levelkosten-Tabelle/Formel, Charakterpanel und nur spielerinitiierter Aufstieg mit manuellem D&D-Beyond-Abgleich, korrektes Reward-Ledger und Wiederholungs-/Fehlerprüfung. |
| 5 – Kampagnen/Wirtschaft (begonnen) | Wechselnde DMs/Spieler, gemeinsame Weltzustände; optionale Währungsdefinitionen, account-/charaktergebundene Guthaben, Umtausch und Gegenstandskatalog; Shop/Freischaltungen/Slots, Inventar/Crafting, separater Handel und Auktionshaus nach sicherem Ledger. |
| 6 – Karten (begonnen) | Pixelgenaue verlustfreie Rekonstruktion mit Überlappung, Zoom-Pyramide/Streaming, geschützte Ebenen, Discord-Navigation. |
| 7 – Web (begonnen) | API-Verträge, Einmal-Token-Login, HTML5-Export, funktionale Parität, öffentliches Regelwerk, Hostingprofile und ggf. Deployment-Adapter. |
| 8 – Integrationen/Betrieb (begonnen) | KI-Adapter (Nachfragen für alle, Befehle nur für Administratoren, einschließlich Admin-Chat für Katalog-/Shopimporte mit Bestätigung), Foundry-DM-Kopiertext und Einfügeformular (Parser zuvor prüfen), Plugins, Backup/Restore, Updater, Diagnose, Testmodus, DE/EN und CI-Release-Matrix. |

## Querschnittstests

- LAN-Setup ohne Discord-Zugang, sicherer lokaler Login, Bindung und Abschaltung testen; öffentliches Portal bleibt separat.
- Quest-Levelbereich serverseitig testen: beide Prüfungen aus, nur Minimum, nur Maximum, beide an; nicht gesetzte Grenzen, Umschalten durch Admin und unberechtigter Änderungsversuch; unter Minimum, auf Minimum, im Bereich, auf Maximum, über Maximum und genau ein gefordertes Level. Charakterwechsel, bestätigter Levelwechsel, Questgrenzenänderung, Warteliste, DM-Auswahl, direkte API-Anfrage und Mindestanzahl beim Start prüfen; keine unzulässigen Plätze oder nachträglichen historischen Änderungen.
- XP-Änderungen lösen keine Aufstiegsprüfung oder Nachricht aus. Fortschrittsanzeige rein lesend, Aufstieg auf Spieleranfrage, manuelles D&D-Beyond-Level, transaktionssichere Kostenbuchung und Rest-XP.
- KI: Der Pfad für Nachfragen kann nichts verändern, auch nicht für Administratoren oder durch geschickt formulierte Texte; Befehle nur für Administratoren, auch über direkte API-Aufrufe; keine KI-Hintergrundaufgaben. Foundry-Import über einen vollständigen Kopiertext testen.

- Jeder Use Case muss ohne Webseite funktionieren. Dieselben fachlichen Tests für Discord/API, optionales Modul deaktiviert = keine Aufgaben/Routen/Befehle aktiv; Daten bleiben erhalten.
- Neuinstallation und Upgrade behalten fakultative Module aus. Einrichtung und partieller Fehler idempotent fortsetzbar.
- Sichere Speicherung und Widerruf von Geheimnissen, einmalige Token, Rollenwechsel, private Daten nie in öffentlichen Antworten/Logs.
- Export/Migration mit Anzahl, Prüfsummen, Ledger-Balance und Rückrolltest; keine doppelte Belohnung.
- Unterschiedliche Spieler-/DM-Belohnungen, accountweite DM-XP, Kontenbindung, levelabhängige Umtauschregeln, Kauf von Freischaltungen/Slots, Shoppreise und berechtigte Katalogimporte testen. API-/Datei-/Textimport mit Duplikatschutz und Quellenbezug; KI-Entwürfe dürfen nur nach aktiver Adminfreigabe gespeichert werden. Keine doppelten Käufe oder Auszahlungen, keine Verwendung reservierter Gegenstände/Guthaben, gleiche Account-ID beim Handel und Auktionshaus standardmäßig sperren; getrennte Konfiguration und Rennbedingungen testen.
- Karten: Originalpixel und Randkoordinaten rekonstruieren, RAM/CPU messen, private Ebenen serverseitig abschirmen.
- Native Build-/Smoke-Tests Linux x86_64/i686/ARM64/ARMv7 und Windows x86_64/i686/ARM64, macOS soweit möglich. Tatsächlich bestandene Zielplattformen ausweisen; Leistung messen statt garantieren.
- Zweisprachige Dokumentationslinks, API-Schemas, Formatierung, Lizenz- und Abhängigkeitsprüfung; Release-Prüfsummen und sichere Update-Kette.
- Originalprojekt-Nennung und Link sind für gewöhnliche Nutzer im Discord-Hauptmenü und im sichtbaren Footer des optionalen Webportals erreichbar; auch mit deaktivierten optionalen Modulen.

## Offene Entscheidungen

- Lizenzbedingungen und Kompatibilität der ausgewählten Abhängigkeiten dokumentieren; die [Projektlizenz](../licensing.md) steht fest.
- Vollständige Plattform- und Bibliothekskompatibilität, genaue Plugin-Sandbox, belastbare Benchmarks.
- Zulässiger automatischer D&D-Beyond-Zugang und konkretes SW-Importer-Parserformat anhand tatsächlich verfügbarer Dateien.
- Finale API-Schemata, Authentifizierungsarchitektur für unterschiedliche Domains, Anbieterbedingungen und Deployment-Adapter.
- Keine Mandantenfähigkeit oder externe Ereignisschnittstelle in Version 1.
