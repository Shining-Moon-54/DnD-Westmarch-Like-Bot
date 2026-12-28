# Änderungsprotokoll / Changelog

## Unveröffentlicht / Unreleased

- Dauerhafte persönliche Trigger und Spielgrenzen je Person (kontoweit und optional pro Charakter), privat als Standard, widerrufbare DM-Freigabe nach Teilnahmeauswahl, Löschung und getrennte Speicherung ohne Kopie in Questarchiven. / Persistent personal triggers and safety boundaries per person (account-wide and optionally per character), private by default, revocable DM access after selection, deletion and separate storage without copies in quest archives.

- Charakterprüfberichte zeigen sämtliche gespeicherten importierten Einträge einschließlich aller Merkmale, Anzahlen und den ausschlaggebenden Listentreffer; längere Berichte bleiben als Datei vollständig lesbar. Keine automatische Ablehnung. / Character review reports show every stored imported entry including all features, counts and the decisive list match; longer reports stay readable in full as an attachment. No automatic rejection.

- Handel zwischen Spielern, Auktionshaus und Herstellung mit Rezepten. Angebotenes und Gebotenes wird beiseitegelegt und beim Ausschalten zurückgegeben. / Trading between players, auction house and crafting with recipes. What is offered or bid is set aside, and returned when the feature is switched off.
- Zoombare Karten mit Markierungen, Ebenen und Nebel des Krieges. Auch sehr große PNG-Bilder werden verlustfrei und mit wenig Arbeitsspeicher zerlegt. Der Ordner `maps` gehört ab jetzt zur Sicherung. / Zoomable maps with markers, layers and fog of war. Even very large PNG images are divided without loss and with little memory. The folder `maps` now belongs to every backup.
- Behoben: Bearbeitet ein Moderator ein Angebot, während jemand kauft, bleibt der verkaufte Vorrat verkauft. / Fixed: if a moderator edits an offer while someone buys, what was sold stays sold.
- Beim Freigeben eines Charakters zeigt der Bot, was sich seit dem Einreichen verändert hat, auch auf D&D Beyond. Der Moderator kann trotzdem freigeben. / When a character is approved, the bot shows what has changed since it was submitted, also on D&D Beyond. The moderator can approve anyway.
- Charaktere können erst in den Ruhestand, wenn keine Quest, keine Auktion, kein Höchstgebot, kein Handelsangebot und keine Herstellung mehr offen ist. / Characters can retire only when no quest, auction, highest bid, trade offer or crafting is open anymore.
- Vor der Session bekommt der DM die Links zu den Charakteren. Stimmt das Level nicht oder nutzt ein Charakter gesperrte Zauber, Talente oder Merkmale, erfahren es DM und Moderatoren. / Before a session, the DM receives the links to the characters. If the level is wrong or a character uses blocked spells, feats or features, DM and moderators are told.
- Behoben: Geänderte Regeln erscheinen auch in Forenbeiträgen, die Discord archiviert hat, samt neuem Titel. / Fixed: changed rules also appear in forum posts that Discord has archived, including a new title.
- Behoben: Verpasste Nachrichten im Hauptmenü verschwinden erst, wenn Discord sie angenommen hat; ein Fehler bei einer Nachricht hält die übrigen nicht mehr auf. / Fixed: missed messages in the main menu disappear only once Discord has accepted them; an error with one message no longer holds back the others.
- Behoben: Eine Quest mit abgelaufenem Anmeldeschluss lässt sich nicht mehr veröffentlichen; vorher wurde sie sofort abgesagt. / Fixed: a quest with a past application deadline can no longer be published; it used to be cancelled at once.
- Herstellung: Geänderte Rezepte müssen neu bestätigt werden, und Währungen nur für DMs können auch hier nur DMs ausgeben. / Crafting: changed recipes have to be confirmed again, and only DMs can spend DM currencies here too.
- Namen von Währungen und Gegenständen sind eindeutig und müssen sichtbare Zeichen enthalten. Höchstens fünf offene Handelsangebote an dieselbe Person. Moderatoren sehen, wenn ein D&D-Beyond-Charakter doppelt angemeldet ist. / Names of currencies and items are unique and need visible characters. At most five open trade offers to the same person. Moderators see when a D&D Beyond character is registered twice.
- `westmarch setup-web --lan` macht die Einrichtung im Heimnetz erreichbar, z. B. für einen Raspberry Pi ohne Bildschirm. Das Zertifikat entsteht automatisch, gilt nur für diese Einrichtung und wird nie gespeichert; die Konsole zeigt seinen SHA-256-Wert. / `westmarch setup-web --lan` makes the setup reachable in the home network, e.g. for a Raspberry Pi without a screen. The certificate is made automatically, is valid for this setup only and is never saved; the console shows its SHA-256 value.
- Wer bei der Einrichtung `http://` statt `https://` öffnet, wird auf demselben Port weitergeleitet. Beim Start auf `127.0.0.1` erklärt der Bot den Zugriff von einem anderen Computer. / Opening `http://` instead of `https://` during setup redirects on the same port. When started on `127.0.0.1`, the bot explains access from another computer.
- Anleitung „Raspberry Pi ohne Bildschirm“ und Beispieldatei `westmarch.service` für den automatischen Start. / Guide "Raspberry Pi without a screen" and example file `westmarch.service` for starting automatically.
- `westmarch data export` legt keine leere Datenbank mehr an. / `westmarch data export` no longer creates an empty database.
- Webseite für Administratoren im lokalen Netzwerk, von Anfang an eingeschaltet: dieselben Seiten wie in Discord, Anmeldung mit einem Einmalcode aus Discord. / Website for administrators in the local network, on from the start: the same pages as in Discord, signing in with a single-use code from Discord.
- Charaktere, Quests und Regelwerk sind jetzt immer an; die übrigen Funktionen lassen sich bei der Einrichtung auswählen. Bisher Eingeschaltetes bleibt an. / Characters, quests and rules are now always on; the other features can be chosen during setup. Whatever was switched on stays on.
- Module mit eigenem Code: Jeder kann Funktionen mit eigenen Seiten, Formularen und Daten ergänzen. Sie laufen abgeschottet; Administratoren sehen vor dem Einschalten, was ein Modul darf. Mit Anleitung, Baukasten und Beispiel „Schwarzes Brett“. / Modules with own code: everybody can add functions with own pages, forms and data. They run in isolation; administrators see what a module may do before enabling it. With a guide, SDK and the example "Notice board".
- Administratoren schalten Module jetzt auch im Hauptmenü ein und aus. / Administrators can now switch modules on and off in the main menu too.
- Administratoren können zehn Rechte einzeln an Rollen verteilen, zum Beispiel Regeln bearbeiten oder den Shop verwalten. Ohne Änderung bleibt alles wie bisher bei Moderatoren und DMs. / Administrators can hand out ten rights to roles one by one, for example editing rules or managing the shop. Without changes, everything stays with moderators and DMs as before.
- Webseite für Spieler, zunächst aus. Mit einer Domain stellt der Bot sie selbst ins Internet, mit HTTPS und einem Zertifikat von Let's Encrypt, das er automatisch erneuert. Verwalten lässt sich der Bot weiterhin nur in Discord und im lokalen Netzwerk. / Website for players, off at first. With a domain, the bot puts it on the internet itself, with HTTPS and a certificate from Let's Encrypt that it renews automatically. The bot can still be administered only in Discord and in the local network.
- Schnittstelle (API) für eigene Portale: Administratoren erlauben einzelne Adressen, deren Besucher sich mit einem Code aus Discord anmelden. Mit Anleitung und einem Beispiel in einer einzigen HTML-Datei. / Interface (API) for own portals: administrators allow single addresses, whose visitors sign in with a code from Discord. With a guide and an example in a single HTML file.
- Module können mehr: Währungen und Gegenstände vergeben oder vom klickenden Benutzer nehmen, öffentlich in einem gewählten Kanal schreiben, zu festen Zeiten arbeiten und von D&D Beyond oder der eigenen Webseite laden. Alles nur nach Freigabe durch Administratoren. Neues Beispiel „Tombola“. / Modules can do more: give currencies and items or take them from the user who clicks, write publicly in a chosen channel, work at fixed times, and load from D&D Beyond or the own website. All of it only after administrators have allowed it. New example "Raffle".
- Auf Wunsch liegen die Gemeinschaftsdaten auf einem PostgreSQL-Server statt in der lokalen Datei: `westmarch data to-postgres` und zurück mit `to-file`. Der Bot vergleicht die Kopie, bevor er umschaltet, und behält die alte Datei. / If you like, the community data is on a PostgreSQL server instead of in the local file: `westmarch data to-postgres`, and back with `to-file`. The bot compares the copy before switching and keeps the old file.
- KI, zunächst aus: Alle können Fragen zu Regeln, Quests und eigenen Charakteren stellen. Administratoren geben Befehle, zum Beispiel Gegenstände aus einer Liste anlegen oder ein Modul installieren, und bestätigen jeden Vorschlag. Den Anbieter wählt der Betreiber mit `westmarch ai setup`; auch Modelle auf dem eigenen Computer gehen. / AI, off at first: everyone can ask questions about rules, quests and own characters. Administrators give orders, for example creating items from a list or installing a module, and confirm every proposal. The operator chooses the provider with `westmarch ai setup`; models on an own computer work too.
- Automatische Sicherungen, zunächst aus: täglich im laufenden Betrieb, mit Karten, Modulen und Konfiguration, auf Wunsch auf einem anderen Datenträger. `westmarch data restore` holt einen Stand zurück oder richtet ein neues Gerät ein. / Automatic backups, off at first: every day while running, with maps, modules and configuration, on another disk if you like. `westmarch data restore` goes back to one of them or sets up a new device.
- `westmarch update` installiert die neueste Version von GitHub: mit Sicherung vorher, Prüfsumme, Probestart und `--undo` für den Weg zurück. Auf Wunsch weist der Bot auf neue Versionen hin; von allein installiert er nichts. / `westmarch update` installs the newest version from GitHub: with a backup first, checksum, test start and `--undo` for the way back. If you like, the bot mentions new versions; it never installs anything by itself.
- `westmarch test-copy` legt eine Kopie für einen Testserver an. Sie kann auf dem echten Server nichts ändern und schickt niemandem private Nachrichten. / `westmarch test-copy` makes a copy for a test server. It cannot change anything on the real server and sends private messages to nobody.

## 0.1.0-alpha.3 — Währungen, Shop, Kampagnen und kürzere Passphrase / Currencies, shop, campaigns and shorter passphrase

Testversion, noch nicht mit einem echten Discord-Server erprobt. Vor dem Update den Bot beenden und den Ordner `westmarch-data` sichern. / Test version, not yet tried with a real Discord server. Stop the bot and back up the folder `westmarch-data` before updating.

### 2026-12-26

- Die Tresor-Passphrase braucht nur noch mindestens 6 statt 12 Zeichen. / The vault passphrase now needs at least 6 instead of 12 characters.
- Eigene Währungen mit Konto- und Charakterguthaben, Questbelohnungen für Spieler und DM, Umtausch mit Kursen nach Charakterlevel und vollständigem Verlauf. / Own currencies with balances for accounts and characters, quest rewards for players and DM, exchange with rates by character level, and a complete history.
- Shop mit Gegenstandskatalog, Listenimport, Vorrat, Kauflimits, Freischaltungen, zusätzlichen Charakterplätzen und Inventar. / Shop with item catalogue, list import, stock, purchase limits, unlocks, additional character slots and inventory.
- Kampagnen mit gemeinsamer Zeitlinie, Weltzustand, NPCs und Fraktionen; Einträge sind einzeln für alle, Teilnehmer, DMs oder nur den Autor sichtbar. / Campaigns with a shared timeline, state of the world, NPCs and factions; each entry is visible to everyone, participants, DMs or only its author.
- Alle neuen Funktionen sind zunächst ausgeschaltet. Vorhandene Daten bleiben ohne Umstellung nutzbar; nach dem Einschalten kann eine ältere Programmversion die Datenbank nicht mehr öffnen. / All new features are off at first. Existing data stays usable without conversion; once they are switched on, older program versions can no longer open the database.

## 0.1.0-alpha.2 — Charaktere, Quests, XP und Regeln / Characters, quests, XP and rules

Testversion, noch nicht mit einem echten Discord-Server erprobt. Zuerst auf einem eigenen Testserver verwenden. / Test version, not yet tried with a real Discord server. Use your own test server first.

### 2026-12-26

- Charaktere mit Prüfung durch Moderatoren, Import von D&D Beyond per Link oder JSON-Datei, XP-Verlauf und Aufstieg nur auf Wunsch des Spielers. / Characters with review by moderators, import from D&D Beyond by link or JSON file, XP history and level-ups only on request of the player.
- Quests mit Anmeldung, einzeln schaltbaren Levelgrenzen, Warteliste, Auswahl, Fristen, Inhaltswarnungen und genau einmal gebuchten Belohnungen für Spieler und DM. / Quests with applications, separately switchable level limits, waiting list, selection, deadlines, content warnings and rewards for players and DM paid exactly once.
- Regelwerk mit Entwürfen, Versionen, Suche und optionalem Forum. / Rules with drafts, versions, search and an optional forum.
- Einstellungen vollständig in Discord; alle neuen Funktionen sind zunächst ausgeschaltet. / Settings completely in Discord; all new features are off at first.
- Lokale Datenbank `westmarch.redb`; Sichern und Umziehen mit `westmarch data export` und `import`. / Local database `westmarch.redb`; backup and move with `westmarch data export` and `import`.
- Einladungslink enthält jetzt „Kanal ansehen“ und „Nachrichten senden“ für Quest-Posts. / The invitation link now includes "View Channel" and "Send Messages" for quest posts.

### 2026-12-25

- Einrichtungs-Webseite funktioniert wieder im Browser: Das Formular wurde immer abgelehnt, und über HTTPS (HTTP/2) lud die Seite nicht. Standardports 80/443 werden erkannt. / Setup website works in browsers again: the form was always rejected and the page did not load over HTTPS (HTTP/2). Default ports 80/443 are recognized.
- Einfacher Ausweichport (4040, 5050, 6060, 7070, 8080, 9090), wenn der gewünschte Port nicht verfügbar ist; `WESTMARCH_SETUP_PORT` für den Start ohne Unterbefehl. / Simple fallback port if the preferred one is unavailable; `WESTMARCH_SETUP_PORT` for starting without a subcommand.
- Unterbrochene Einrichtung lässt sich mit denselben Daten fortsetzen; `doctor` erkennt unvollständige und beschädigte Dateien und meldet sie über den Rückgabewert. / An interrupted setup can be resumed with the same data; `doctor` detects incomplete and damaged files and reports them through its exit code.
- `doctor`, `run` und `module` legen bei falschem `--data-dir` kein Verzeichnis mehr an. / `doctor`, `run` and `module` no longer create a directory for a wrong `--data-dir`.
- Ein inkompatibles Modul sperrt die übrigen nicht mehr. / An incompatible module no longer blocks the others.
- Discord: Module per Auswahlmenü öffnen, Vorschläge für die Modul-ID, keine Gateway-Intents mehr. / Discord: open modules from a menu, suggestions for the module ID, no gateway intents anymore.
- Discord-Bibliothek von serenity auf twilight umgestellt; damit entfallen sieben bekannte Sicherheitsmeldungen veralteter TLS-Bibliotheken. / Switched the Discord library from serenity to twilight, which removes seven known advisories of outdated TLS libraries.
- Modul-Downloads nur noch von GitHub, jetzt einschließlich GitHub Releases. / Module downloads from GitHub only, now including GitHub Releases.
- Erlaubte Netzwerkziele für künftige ausführbare Module verbindlich festgelegt. / Defined the mandatory network destinations for future executable modules.
- Schnellere Antworten mit weniger CPU-Last: Modulliste bleibt im Speicher, ein einziger Arbeits-Thread. / Faster answers with less CPU load: module list stays in memory, a single worker thread.
- Links in den Anleitungen der ZIP-Pakete funktionieren. / Links in the guides inside the ZIP packages work.
- CI prüft zusätzlich Clippy, bekannte Schwachstellen und die Webseite in Chrome; allgemeiner Release-Workflow für Versions-Tags. / CI additionally checks Clippy, known vulnerabilities and the website in Chrome; general release workflow for version tags.

### 2026-12-21

- Explizites lokales Update deklarativer, deaktivierter Panel-Module aus Datei oder HTTPS (SHA-256, passende ID/API, strikt höhere SemVer-Version). / Explicit local update of disabled declarative panel modules from file or HTTPS (SHA-256, matching ID/API, strictly higher SemVer version).
- Kontrollierte Entfernung deaktivierter Module ohne installierte Abhängige; andere Einträge und Daten bleiben erhalten. / Controlled removal of disabled modules without installed dependants; other entries and data are retained.
- Neue Abhängigkeitszyklen werden bei Installation/Update erkannt und abgelehnt; keine automatische Aktivierung. / New dependency cycles are rejected during install/update; no automatic activation.
- Bestehendes JSON-Registerformat und Paket-API 1 bleiben unverändert. / Existing JSON registry format and package API 1 are unchanged.
- Neue Core-Tests für Upgrade-Validierung, zyklische Abhängigkeiten, Entfernen, konkurrierende Aktionen; CLI-Lebenszyklustest erweitert. / New core tests for upgrade validation, dependency cycles, removal, concurrent operations; extended CLI lifecycle test.

## 0.1.0-alpha.1 — Core

- Ausführbarer Rust-Workspace, CLI, temporäre lokale HTML5-Ersteinrichtung, Discord-Adapter mit Hauptmenü und Administrator-Modulverwaltung / Executable Rust workspace, CLI, temporary local HTML5 setup, Discord adapter with main menu and administrator module management.
- Verschlüsselter Token-Tresor, atomar persistenter Modulstatus, separate Panel-Pakete mit SHA-256 und Abhängigkeiten; bei Installation deaktiviert / Encrypted token vault, atomic persistent module state, separate panel packages with SHA-256 and dependencies; disabled upon installation.
- Lokale Offline-Tests (Linux x86_64), Build-Matrix für weitere Zielplattformen / Local offline tests (Linux x86_64), build matrix for additional targets. Kein Live-Discord-Test ohne eigene Zugangsdaten / No live Discord test without operator credentials.
- Vollständige Fachmodule und ausführbare Plugin-Sandbox bleiben geplant / Full business modules and executable plugin sandbox remain planned.

- Modul-Download berücksichtigt ein lokal konfiguriertes CA-Zertifikatsbündel; bytegenaue SHA-256-Pakete auch unter Windows / Module download honors a locally configured CA certificate bundle; byte-exact SHA-256 packages on Windows as well.

## Planung / Planning

### 2026-12-25

- Optionale Quest-Levelgrenzen präzisiert: Administratoren können Mindest- und Höchstlevelprüfung unabhängig voneinander ein-/ausschalten. Aktive, festgelegte inklusive Grenzen sind verbindlich; unzulässige Anmeldungen ablehnen bzw. vor Beginn abbrechen, serverseitig für Discord und Web. Geplant im Quest-Modul, noch nicht implementiert. / Specified optional quest level limits: administrators can independently enable/disable minimum and maximum checks. Enabled configured inclusive limits are mandatory; reject ineligible applications or cancel before start, server-side for Discord and web. Planned quest module, not implemented yet.

### 2026-12-18

- Zweisprachige README mit KI-Hinweis und verlinkter Dokumentation / Bilingual README with AI disclosure and linked documentation.
- Anforderungen, Architektur, Setup, Betrieb, Workflows und Roadmap dokumentiert / Recorded requirements, architecture, setup, operations, workflows and roadmap.
- Beispielkonfiguration und Schutz vor versehentlich eingecheckten Laufzeitdaten / Example configuration and protection against accidentally committed runtime data.
- MIT-basierte Projektlizenz v1.0 mit sichtbarer Namensnennung und Original-Link für nutzerseitig bereitgestellte Instanzen / MIT-derived project license v1.0 with visible attribution and original link for user-facing deployments.
- Temporäre LAN-Verwaltung, XP-Modelle und ausschließlich spielerinitiierter Levelaufstieg, Charakterpanel, Foundry-Kopierimport, frei wählbare Frontend-Technik und ausschließlich aktiv aufgerufene Admin-KI spezifiziert / Specified temporary LAN administration, XP models and player-only initiated leveling, character panel, Foundry paste import, free choice of frontend technology and explicit administrator-only AI.
- Accountweite DM-Belohnungen, frei konfigurierbare Währungen/Umtauschregeln, Gegenstandskatalog, Shop, Handel und optionales Auktionshaus sowie API-/Datei-/KI-Import mit Adminbestätigung geplant; Handel eigener Charaktere standardmäßig verboten / Specified account-wide DM rewards, configurable currencies/exchanges, item catalog, shop, trading and optional auction house plus API/file/AI imports with admin confirmation; same-owner trades prohibited by default.
- Vor der Core-Alpha noch keine implementierte Software / No implemented software before the core alpha.
