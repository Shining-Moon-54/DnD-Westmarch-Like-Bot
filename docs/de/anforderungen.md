# Anforderungen

[Übersicht](README.md) · [English](../en/requirements.md)

## Verbindliche Grundsätze

- Rust als Implementierungssprache. Native Releases für Linux und Windows auf x86, x86_64 und ARM64; ARMv7 und weitere Zielplattformen einschließlich macOS nach Kompatibilitätstests. Geringer Ressourcenverbrauch und zuverlässiger Dauerbetrieb, auch auf einem Raspberry Pi.
- Selbsthosting: eine Bot-Instanz verwaltet zunächst genau einen Discord-Server mit eigener Discord-Anwendung. Keine verpflichtende zentrale Cloud.
- Fest eingebaut und immer an sind Charaktere, Charakterimport samt D&D Beyond, Regeln und Quests, dazu die Administrationswebseite (im lokalen Netzwerk, abschaltbar). Alles andere ist optional und bei der Einrichtung auswählbar. Jeder soll eigene Module mit eigenem Code ergänzen können.
- Administratoren legen fest, wer was darf. Feste Administratorrechte, vor allem das Verteilen der Rechte, sind nicht übertragbar, auch nicht an Moderatoren, Module oder die KI.
- Alle optionalen Module starten deaktiviert; Aktivierung und Konfiguration über die Bot-Verwaltung. Auch neue Module nach Updates bleiben ausgeschaltet. Nur Core-Funktionen sind verpflichtend.
- **Funktionsgleichheit:** Discord und optionales Webportal bieten dieselben fachlichen Funktionen und Verwaltungspunkte. Keine Funktion setzt das Webportal voraus. Die Benutzeroberfläche darf plattformbedingt anders aussehen.
- Temporäre lokale Verwaltungswebseite als Teil des Core-Setups bei erkanntem geeignetem privaten Netzwerk; alternativ CLI/Loopback. Nach Einrichtung unabhängig vom optionalen Webportal abschaltbar.
- Mitgeliefertes Webportal als statische HTML5-, CSS- und JavaScript-Dateien. Eigene Frontends dürfen beliebige Technologien nutzen und verwenden die dokumentierte API; Hosting und automatisches Deployment sind optional.
- Sichtbare Namensnennung und Link zum [Originalprojekt](https://github.com/Shining-Moon-54/DnD-Westmarch-Like-Bot) entsprechend der [Lizenz](../licensing.md) sind Teil des Core-Discord-Menüs und des optionalen Webfrontends, nicht eines abschaltbaren Moduls; Branding frei anpassbar.
- Deutsch und Englisch für Benutzeroberfläche und menschengerechte Markdown-Dokumentation. Englischer, verständlicher Quellcode mit modularer Ordnerstruktur.
- Mandantenfähigkeit ist vorerst nicht Bestandteil der Umsetzung. Keine separate externe Ereignis-/Integrationsschnittstelle; interne Ereignisverarbeitung zur zuverlässigen Synchronisierung bleibt möglich.

## Module

| Modul | Anforderungen |
|---|---|
| Core | Konfiguration, Speicherabstraktion, Identität/Berechtigungen, Discord-Anbindung, Modul- und Plugin-Verwaltung, Schema-Migrationen, sicheres Fehlerprotokoll |
| Charaktere | Mehrere Charaktere pro Nutzer; interaktive Übersicht mit bestätigtem Level, XP-Fortschritt zum nächsten Level, Währungen, Status, Klassen, Charakterdaten, Inventar und Charakterbogen-Link; Aufstieg ausschließlich auf Initiative des Spielers |
| D&D Beyond | Bereitgestellte JSON-Daten importieren und aktualisieren, Quellenidentität speichern; automatischer Abruf nur mit zulässigem Zugang |
| Prüfung | Regelwerke, 2014/2024, Homebrew, Klassen, Völker, Talente, Zauber, Gegenstände und Voraussetzungen prüfen; vollständiger Bericht für menschliche Prüfer |
| XP und Wirtschaft | D&D Beyond auf Milestone; Bot verwaltet XP je Charakter. Quest-, Zeit- oder kombinierte Vergabe, Schwierigkeitswerte, individuelle Levelkosten oder skalierende Formel; Aufstiegsprüfung nur auf Spieleranfrage, manueller Aufstieg auf D&D Beyond; frei definierbare Währungen mit Account-/Charakterbindung, getrennte Spieler-/DM-Belohnungen und accountweiter DM-XP-Pool, transaktionssichere Historie |
| Quests | Interaktive Anmeldungen, Charakterwahl, Zeit/Datum/Dauer, optional durch Administratoren getrennt aktivierbare inklusive Mindest-/Höchstlevelprüfung (aktive Grenzen verbindlich), Minimum/Maximum, DM-Auswahl, Warteliste, private Benachrichtigungen, Abschluss und Archiv |
| Kampagnen | Serverweite, verzweigte Handlungsstränge mit wechselnden Spielern, Charakteren und DMs; gemeinsame Konsequenzen, NPCs, Fraktionen und Zeitlinie |
| Regeln | Ein versioniertes Regelwerk: interaktives Discord-Menü, automatisch verwaltetes Forum, öffentliche optionale Webseite; strukturierte Regelprüfung verknüpfen |
| Weltkarten | Verlustfreie Originalkacheln mit exakten Pixelkoordinaten, Überlappung, Zoomstufen, Markierungen, öffentliche und geschützte Ebenen |
| Inventar/Crafting | Gegenstandskatalog, Inventar, Herstellung und Downtime; importierte, selbst angelegte und erlaubte Homebrew-Gegenstände; API-/Datei-/Text-Import und optionaler KI-Importassistent |
| Wirtschaft und Shop | Frei konfigurierbare Währungen, DM-only-Währungen, Umtauschkurse einschließlich bestätigtem Charakterlevel, Waren, Freischaltungen, Charakterslots und konfigurierbare Preise |
| Handel | Separat aktivierbarer direkter Spielerhandel; Handel zwischen eigenen Charakteren standardmäßig gesperrt, separat konfigurierbar |
| Auktionshaus | Separat aktivierbar, Angebote, Gebote/Sofortkauf, Ablauf, Gebühren, treuhänderische Reservierung und protokollierte Abwicklung; gleicher Eigentümer standardmäßig gesperrt |
| Web | Statische HTML5-Dateien, tokenbasierter Login über Bot, REST/OpenAPI, freie Wahl des Hosts oder eigene Webseite |
| KI | Optional; nachfragen darf jeder, Befehle geben nur Administratoren, auf [getrennten Pfaden im Bot](betrieb.md#ki); keine automatischen Aufrufe; Admin-Chat für angeforderte Shop-/Katalogentwürfe mit expliziter Übernahme; eigene Schlüssel, Anbieter-/Protokolladapter, lokale Modelle, Kostenkontrolle |
| Betrieb | Optionales Backup, Updates, Diagnose, Testmodus, Lokalisierung, Plugin-Erweiterungen |

## Automatische Entscheidungen

Strukturell unzulässige Questausschreibungen werden automatisch abgelehnt und unterbesetzte Quests starten nicht. Questanmeldungen außerhalb aktivierter und festgelegter Levelgrenzen sind unzulässig; maßgeblich ist das bestätigte Charakterlevel. Administratoren können Mindest- und Höchstlevelprüfung unabhängig voneinander abschalten; bei beiden deaktivierten Grenzen gibt es keine Levelbeschränkung. Dagegen werden Charaktere bei Regelverstößen **niemals automatisch abgelehnt**: Ein Administrator oder Moderator entscheidet anhand des vollständigen Prüfberichts. KI wird nie automatisch aufgerufen und trifft keine Zulassungs-, Belohnungs- oder Verwaltungsentscheidungen. XP-Buchungen lösen keine automatische Aufstiegsprüfung oder Benachrichtigung aus.

[Quest-Abläufe und Integrationen](workflows.md) · [Wirtschaft, Shop und Auktionshaus](wirtschaft.md)
