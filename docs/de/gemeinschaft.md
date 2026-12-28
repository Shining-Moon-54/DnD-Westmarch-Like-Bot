# Charaktere, Quests, Kampagnen, Währungen, Shop, Handel und Karten benutzen

[Übersicht](README.md) · [English](../en/community.md)

Beschreibt, was der Bot kann. Handel, Auktionshaus, Herstellung und Karten sind nach 0.1.0-alpha.3 dazugekommen. Konto, Shop und Kampagnen gibt es seit 0.1.0-alpha.3, alles andere seit 0.1.0-alpha.2. Alles läuft über `/westmarch` in Discord; Administratoren können dieselben Seiten auch im [Browser](#webseite-für-administratoren) öffnen. Getestet mit einem nachgebauten Discord, noch nicht mit einem echten Server.

## Einschalten (Administrator)

Charaktere, Quests und Regelwerk sind immer an. Alles andere ist aus, solange es nicht bei der Einrichtung ausgewählt wurde. `/westmarch` → **Einstellungen**:

1. **Optionale Funktionen** wählen: Währungen und Konto, Shop und Inventar (braucht Währungen), Kampagnen, Handel, Auktionshaus und Herstellung (brauchen jeweils den Shop), Karten, [Webseite für Spieler](#webseite-für-spieler), [KI](#ki), [automatische Sicherungen](#sichern-und-umziehen), [Hinweis auf neue Versionen](alpha.md#aktualisieren).
2. **Moderatorenrolle** (prüft Charaktere, pflegt Regeln) und **DM-Rolle** (schreibt Quests aus) festlegen. Administratoren dürfen immer beides. Feiner geht es unter [Rechte verteilen](#rechte-verteilen).
3. **Kanal für Quest-Posts** wählen. Der Bot braucht dort „Kanal ansehen“ und „Nachrichten senden“. Ohne Kanal funktionieren Quests nur über das Menü.
4. Schaltflächen darunter: Questregeln, Levelkosten, Belohnungen, Inhalte und Forum.

| Einstellung | Bedeutung |
|---|---|
| Mindestzahl an Spielern | Gilt für jede Quest. Ein höherer Wert der Quest geht vor; der DM zählt nicht mit. |
| Mindest-/Höchstlevel prüfen | Einzeln schaltbar. Nur eingeschaltete Prüfungen gelten; Grenzen sind inklusiv. |
| Plätze automatisch vergeben | Zum Anmeldeschluss nach Reihenfolge, Nachrücken bei Abmeldung. Sonst wählt der DM. |
| Zeitzone | Für eingetippte Zeiten. Discord zeigt jedem die eigene Ortszeit. |
| Levelkosten | Startwert plus Zuwachs je Level, dazu Ausnahmen wie `3=14, 4=12`. Danach erscheint die ganze Tabelle. |
| Belohnungen | XP je Quest und je Stunde, getrennt für Spieler und DM. Prozent nach Schwierigkeit, z. B. `hard=150`. Abgerundet wird erst das Ergebnis. |
| Erlaubte/gesperrte Inhalte | Markiert Einträge im Prüfbericht. Gesperrt geht vor. Es wird nie automatisch abgelehnt. |

## Rechte verteilen

`/westmarch` → **Rechte verteilen**, nur für Administratoren. Jedes Recht lässt sich einzeln bis zu zehn Rollen geben; sie ersetzen dann die üblichen. **Üblich** stellt den alten Zustand wieder her, **Nur Administratoren** nimmt das Recht allen anderen.

| Recht | Üblich |
|---|---|
| Charaktere prüfen und XP korrigieren, Quests anderer verwalten, Regeln bearbeiten, Konten ansehen und korrigieren, Katalog und Shop verwalten, Rezepte verwalten, Auktionen anderer abbrechen | Moderatoren |
| Quests ausschreiben, Kampagnen gestalten, Karten bearbeiten | Moderatoren und DMs |

Einstellungen, Währungen, Module, Webseite und das Verteilen der Rechte bleiben immer bei Administratoren. Änderungen gelten sofort. Wer Kampagnen gestaltet oder Karten bearbeitet, sieht dort auch, was nur für DMs ist. „@everyone“ gilt nicht als Rolle.

## Webseite für Administratoren

Zeigt dieselben Seiten wie Discord, mit mehr Platz und Dateiauswahl. Sie ist von Anfang an eingeschaltet und nur aus dem Netzwerk erreichbar, in dem der Bot läuft. Spieler können sie nach dem [Einschalten](#webseite-für-spieler) ebenfalls benutzen.

1. In Discord `/westmarch` → **Webseite** → **Code zum Anmelden**. Der Code gilt fünf Minuten und nur einmal.
2. Eine der dort angezeigten Adressen im Browser öffnen, z. B. `http://192.168.0.5:8088`, und den Code eingeben. `127.0.0.1` funktioniert nur auf dem Gerät des Bots selbst.

- Die Anmeldung endet nach 24 Stunden ohne Benutzung, spätestens nach sieben Tagen, und bei jedem Neustart des Bots. „Überall abmelden“ in Discord beendet sie sofort auf allen Geräten.
- Der Bot prüft bei jeder Anfrage, welche Rechte die Person gerade hat. Entzogene Rechte wirken spätestens nach einer Minute.
- Ausschalten oder den Port ändern: **Webseite** → **Einstellungen der Webseite**. Ist der Port belegt, nimmt der Bot 4040, 5050, 6060, 7070, 8080 oder 9090.
- Die Verbindung ist unverschlüsselt (HTTP). Wer im selben Netzwerk mitlesen kann, sieht die Seiten und könnte die Anmeldung übernehmen. Deshalb nicht in fremden oder öffentlichen Netzwerken benutzen und **diesen Port nie im Router freigeben**. Für das Internet gibt es einen eigenen, verschlüsselten Weg. Bot-Token und Passphrase kommen auf der Webseite nicht vor.

## Webseite für Spieler

Zunächst aus. Spieler sehen dort dieselben Seiten wie in Discord und melden sich genauso an: `/westmarch` → **Webseite** → **Code zum Anmelden**. Einschalten unter **Webseite** → **Einstellungen der Webseite** → „Auch für Spieler“. Ohne Domain ist sie nur im lokalen Netzwerk erreichbar.

### Ins Internet stellen

Der Bot stellt die Webseite selbst ins Internet und besorgt das Zertifikat für HTTPS. Ein eigener Webserver ist nicht nötig.

1. **Domain besorgen**, die auf deinen Internetanschluss zeigt. Ändert sich deine Adresse regelmäßig, hilft ein DynDNS-Dienst; viele Router melden neue Adressen automatisch. Eine Subdomain wie `westmarch.example.org` reicht.
2. **Im Router** Port **443** (TCP) auf das Gerät des Bots weiterleiten, dort auf Port **8443**. Auf einem gemieteten Server gibt es keinen Router: Dort Port 443 auf 8443 umleiten oder dem Programm Port 443 erlauben und als Port für das Internet 443 eintragen.
3. In Discord **Webseite** → **Einstellungen der Webseite**: „Auch für Spieler“ wählen und die Domain eintragen.
4. Nach etwa einer Minute zeigt die Seite **Webseite** die Adresse. Klappt etwas nicht, steht dort für Administratoren der Grund. Der Bot versucht es alle 15 Minuten, später alle sechs Stunden; nach einem Neustart sofort.

Gut zu wissen:

- **Keine Verwaltung aus dem Internet:** Einstellungen, Module und Rechte gibt es dort auch für Administratoren nicht, nur in Discord und im lokalen Netzwerk. Rechte über Rollen, etwa für Moderatoren und DMs, gelten überall.
- **Zertifikat:** Es kommt kostenlos von [Let's Encrypt](https://letsencrypt.org) und wird automatisch erneuert. Mit dem Eintragen der Domain stimmst du dessen [Bedingungen](https://letsencrypt.org/repository/) zu. Der Name der Domain wird in öffentlichen Listen sichtbar, wie bei jedem Zertifikat. Zertifikat und Schlüssel liegen in `website-certificate.json` im Datenordner; die Datei nicht weitergeben.
- **Kein Zugriff von außen möglich?** Manche Anschlüsse haben keine eigene öffentliche IPv4-Adresse („DS-Lite“, „CGNAT“). Dann muss die Domain auf die IPv6-Adresse des Geräts zeigen und der Router Port 443 dafür freigeben. Bei IPv6 leitet der Router nicht auf einen anderen Port um, daher als Port für das Internet 443 eintragen; unter Linux braucht das Programm dafür eine Erlaubnis, siehe unten. Oder beim Anbieter nach einer öffentlichen IPv4-Adresse fragen.
- **Zu Hause geht die Adresse nicht?** Manche Router erreichen die eigene Domain nicht von innen. Dort die Adresse aus dem lokalen Netzwerk benutzen.
- **Port 443 unter Linux:** In `westmarch.service` unter `[Service]` die Zeile `AmbientCapabilities=CAP_NET_BIND_SERVICE` ergänzen.
- **Eigene Gestaltung:** Andere Webseiten können die Daten des Bots benutzen, siehe [Ein eigenes Portal bauen](portal.md).
- **Ausschalten:** „Auch für Spieler“ abwählen oder die Domain leeren. Alle Anmeldungen aus dem Internet enden sofort.

## Charaktere und Aufstieg

- Anlegen über einen Link von D&D Beyond (Charakter dort auf „Public“), eine hochgeladene JSON-Datei oder von Hand. Moderatoren sehen alle importierten Einträge und geben frei, verlangen Änderungen oder lehnen ab. Beim Freigeben vergleicht der Bot noch einmal mit dem eingereichten Stand, bei verlinkten Charakteren direkt mit D&D Beyond. Nur wenn sich etwas verändert hat, zeigt er die Unterschiede; der Moderator kann trotzdem freigeben.
- **Prüfbericht:** Alle gespeicherten importierten Einträge, auch erlaubte und unbekannte Klassen-/Volksmerkmale, erscheinen mit dem ausschlaggebenden Treffer (Name oder allgemeiner Eintrag `homebrew`) in den aktuellen Listen. Eine Sperre geht einer Erlaubnis vor; ohne Treffer bleibt der Inhalt unbekannt und gilt nicht als vom Bot erlaubt. Die Anzahlen und gesperrten Einträge stehen zuerst. Lange Discord-Berichte enthalten den vollständigen Text als `details.txt`; im Browser steht der vollständige Text direkt. Fehlende Importdaten lassen sich nicht prüfen. Das ist ein Listenabgleich, keine vollständige Charakterprüfung (z. B. Voraussetzungen oder versionierte Regel-IDs); die Entscheidung bleibt beim Moderator. Der Bericht ist privat.
- **Ruhestand** geht erst, wenn nichts mehr offen ist: keine laufende Quest, keine Auktion, kein Höchstgebot, kein Handelsangebot und keine Herstellung.
- Der Bot fragt D&D Beyond nur auf ausdrücklichen Knopfdruck des Spielers beim Freigeben durch einen Moderator und einmal vor einer Session ab. Die Schnittstelle ist nicht offiziell. Der Projektinhaber hat die Nutzung für dieses private Projekt freigegeben; **für ein kommerzielles Projekt muss sie vorher geklärt werden.**
- XP lösen nie einen Aufstieg oder eine Nachricht aus. Der Spieler wählt „Aufstieg prüfen“, beginnt ihn, ändert das Level selbst auf D&D Beyond und schließt ihn ab. Erst dann werden die XP genau einmal abgezogen; der Preis steht seit Beginn fest.
- Bei verknüpften Charakteren muss D&D Beyond das neue Level zeigen. Bei einer hochgeladenen Datei vertraut der Bot ihrem Inhalt.
- XP-Korrekturen durch Moderatoren brauchen eine Begründung und stehen im Verlauf.

## Quests

Entwurf → Veröffentlichen → Anmeldungen → Teilnehmer wählen → Beginnen → Abschließen.

- **Anmelden** zeigt nur passende Charaktere und nennt bei den anderen den Grund. Den freiwilligen Anmeldehinweis sehen Questverwalter; er wird beim Questende gelöscht. Die dauerhaften Spielgrenzen sind davon getrennt.
- Ändern sich Level, Grenzen oder Einstellungen, prüft der Bot offene Anmeldungen erneut und informiert Betroffene privat. Laufende Quests bleiben unverändert.
- **Anmeldeschluss:** Gibt es insgesamt zu wenige Anmeldungen, wird die Quest abgesagt. Sonst erinnert der Bot den DM an die Auswahl. **Beginn:** Sind zu wenige Spieler ausgewählt, wird sie abgesagt.
- **Vor der Session:** Eine Stunde vor dem Beginn, spätestens beim Beginnen, bekommt der DM privat die Links zu den Charakteren. Der Bot lädt sie dabei einmal von D&D Beyond und prüft das Level und die gesperrten Inhalte. Nur wenn etwas nicht stimmt, steht es dabei, und auch die Moderatoren erfahren es: im **Kanal für Moderatoren** (Einstellungen → Inhalte und Forum), sonst privat, wer den Charakter freigegeben hat. Die Quest wird dadurch nie aufgehalten.
- **Was geprüft wird:** Level im Vergleich zum Bot und Namen auf der Liste „Gesperrte Inhalte“ (Volk, Klasse, Unterklasse, Hintergrund, Talente, Zauber, Gegenstände, Merkmale). Nicht geprüft werden Attributswerte, Trefferpunkte, die Zahl der Zauber und Charaktere ohne Link.
- **Abschließen:** Dauer und Anwesende bestätigen, dann bucht der Bot die XP genau einmal. DM-XP sammeln sich auf dem Konto; ob sie auf eigene Charaktere übertragbar sind, bestimmt der Administrator.
- Private Nachrichten blockiert? Dann wartet der Text im Hauptmenü.

## Persönliche Spielgrenzen

Öffne **Meine Spielgrenzen** im Hauptmenü oder **Spielgrenzen** beim eigenen Charakter. Harte Grenzen, weiche Grenzen, Vorwarnungen und weitere Hinweise können kontoweit und je Charakter getrennt gespeichert werden. Standardmäßig sind sie privat. Jede Freigabe erlaubt ausdrücklich dem zuständigen DM einer offenen oder laufenden Quest, für die du ausgewählt bist, das jeweilige Profil zu lesen. Vor der Auswahl, nach Abwahl und nach Questende besteht kein Zugriff. Admins und Moderatoren haben kein Sonderrecht. Der DM erhält nur einen allgemeinen Hinweis und liest die aktuelle Fassung auf der privaten Questseite. Nichts wird in Anmeldungen, Archiv, öffentliche Beiträge, KI-Anfragen oder Modul-/Portalzusammenfassungen kopiert.

Ändern, Freigabe widerrufen oder einzelne bzw. sämtliche Profile löschen ist jederzeit möglich, auch im angemeldeten persönlichen Panel. Bei Charakterruhestand wird dessen eigenes Profil entfernt. Es gibt keine automatische Ablehnung anhand der Angaben. Behandle sie vertraulich; bereits gelesene Informationen lassen sich nicht zurückholen. Vollständige Datenbankexporte und Sicherungen enthalten die Angaben als lesbaren Text. Alte Sicherungen können gelöschte Angaben weiter enthalten: Zugriff beschränken und Aufbewahrung/Löschung getrennt regeln. Kopien für Testserver schließen diese Profile aus; auch beim Trennen einer wiederhergestellten Produktionssicherung werden sie entfernt.

## Regelwerk

Moderatoren schreiben Entwürfe und veröffentlichen sie ausdrücklich. Alte Versionen bleiben abrufbar. Spieler blättern und suchen im Menü. Ist ein Forum eingestellt, legt der Bot je Regel einen Beitrag an und aktualisiert ihn; gelöschte Beiträge entstehen bei der nächsten Änderung neu.

## Währungen und Konto

- **Anlegen** (Administrator): `/westmarch` → **Konto** → **Währungen verwalten**. Name, Symbol und Beträge bestimmst du; der Bot gibt nichts vor. Ob eine Währung zum Konto oder zum Charakter gehört und wie viele Nachkommastellen sie hat, steht nach dem Anlegen fest.
- **Belohnungen** je Quest und je Stunde, getrennt für Spieler und DM. Die Prozente nach Schwierigkeit gelten wie bei XP. Gebucht wird beim Abschluss der Quest zusammen mit den XP, genau einmal. DM-Belohnungen gehen immer auf das Konto.
- **Nur für DMs:** Solche Währungen verdienen und nutzen nur DMs. Wer die Rolle verliert, behält das Guthaben.
- **Umtausch** gibt es nur in den angelegten Richtungen. Einstellbar sind Kurs, Zuschlag je Charakterlevel, Gebühr und Mindestlevel. Getauscht wird in ganzen Schritten, deshalb geht nichts durch Runden verloren.
- Vor jedem Umtausch und Kauf zeigt der Bot Preis und Guthaben. Ändert sich bis zur Bestätigung etwas davon, bucht er nicht. Doppelte Klicks zahlen nicht doppelt.
- Moderatoren korrigieren Guthaben und Gegenstände auf der Prüfseite eines Charakters, immer mit Begründung. Damit lassen sich auch Käufe zurücknehmen. Jede Buchung steht im Verlauf.

## Shop und Inventar

- **Katalog** (Moderatoren): Gegenstände einzeln anlegen oder als Liste einfügen, je Zeile `Name | Kategorie | Seltenheit | Quelle | Beschreibung`. Vorhandene Namen bleiben unverändert. Nur Inhalte eintragen, die du verwenden darfst; bei SRD-Inhalten die Lizenz als Quelle nennen.
- **Angebote:** Währung, Preis, Vorrat, Höchstzahl je Person, Mindestlevel und Rolle. Zu einem Gegenstand sind mehrere Angebote möglich. Namen von Gegenständen und Währungen gibt es nur einmal.
- **Freischaltungen** gehören zum Konto statt zu einem Charakter, zum Beispiel ein besonderes Volk. Der Bot merkt sie sich, gewährt aber keine Discord-Rollen.
- **Charakterplätze:** Unter „Währungen verwalten“ lässt sich die Zahl der Charaktere je Person begrenzen. Weitere Plätze kann der Shop verkaufen, zusammen höchstens 25.
- Spieler sehen ihre Gegenstände beim Charakter unter **Inventar** und können sie dort verbrauchen.

## Handel und Auktionshaus

Gehandelt wird nur, was du freigibst: Währungen beim Anlegen oder Bearbeiten mit „Handelbar“, Gegenstände im Katalog mit „Handel erlauben“. Währungen nur für DMs lassen sich nicht freigeben.

- **Handel:** Ein Spieler bietet einer bestimmten Person etwas an, zum Beispiel `2 Heiltrank` gegen `50 Gold`, oder verschenkt es. Nur diese Person kann annehmen oder ablehnen. Nach sieben Tagen ohne Antwort kommt alles zurück. Je Person sind höchstens fünf offene Angebote an dieselbe andere Person möglich.
- **Auktionen:** Gegenstände mit Startpreis, optionalem Sofortkauf und Dauer. Wer überboten wird, bekommt sein Gebot sofort zurück und eine Nachricht. Nach dem ersten Gebot können nur noch Moderatoren abbrechen.
- Angebotenes und Gebotenes legt der Bot beiseite, es lässt sich also nicht doppelt ausgeben. Schaltest du Handel oder Auktionshaus aus, bekommen alle ihre Sachen zurück.
- **Konto → Währungen verwalten → Handelsregeln:** Gebühren in Prozent (nur auf Währungen, abgerundet; sie verschwinden aus dem Umlauf), Gebotsschritt, längste Dauer. Geschäfte zwischen Charakteren derselben Person sind gesperrt und lassen sich für Handel und Auktionshaus getrennt erlauben.

## Herstellung

- Moderatoren legen Rezepte im Katalog beim fertigen Gegenstand an: Anzahl, Zutaten je Zeile wie `2 Eisen` oder `50 Gold`, Dauer in Stunden, Mindestlevel.
- Die Zutaten werden beim Beginn verbraucht. Ein Charakter stellt immer nur eine Sache gleichzeitig her und bekommt sie nach Ablauf der Zeit, samt Nachricht.
- **Downtime:** Lege dafür eine eigene Währung an, zum Beispiel „Downtime-Tage“, vergib sie als Questbelohnung und verlange sie als Zutat.

## Kampagnen

Kampagnen sind Handlungsbögen für den ganzen Server. Jeder DM kann sie fortsetzen.

- Einträge sind Kapitel, Ereignisse, Weltzustände, NPCs oder Fraktionen. Sichtbar sind sie für alle, für Teilnehmer und DMs, nur für DMs oder nur für dich. Private Einträge zeigt der Bot auch Moderatoren nicht; wer die Datenbank exportieren kann, kann sie lesen.
- Ändern zwei DMs denselben Eintrag gleichzeitig, überschreibt der zweite nichts, sondern wird gebeten, ihn neu zu öffnen. Die letzten 20 Versionen bleiben für DMs abrufbar.
- Auf der Seite einer Quest wählt der DM die Kampagne. Nach dem Abschluss erscheint die Quest dort, und die Anwesenden gelten als Teilnehmer.

## Karten

**Karten** im Menü öffnet eine Karte als Bild. Mit den Pfeilen bewegst du den Ausschnitt, mit ➕ und ➖ zoomst du bis zur Originalgröße.

- **Neue Karte (DMs):** eine PNG-Datei hochladen, bis 64 MiB und höchstens so groß, wie Discord es erlaubt. Größere Dateien vorher in den Ordner `maps/import` im Datenverzeichnis legen und im Formular auswählen; die Datei wird dabei zur Karte verschoben. Möglich sind 49.152 Pixel je Seite und eine Milliarde insgesamt. JPEG, WebP und PNG mit „Interlacing“ bitte vorher als normales PNG speichern.
- **Markierungen** haben eine Nummer im Bild und einen Text im Menü darunter. Rot sehen alle, violett nur DMs.
- **Ebenen** sind weitere PNG-Bilder in genau derselben Größe, meist durchsichtig, zum Beispiel Straßen oder Geheimgänge. Jede ist für alle oder nur für DMs sichtbar.
- **Nebel** verdeckt die ganze Karte, bis DMs Teile des gezeigten Ausschnitts aufdecken. Markierungen im Nebel bleiben ebenfalls geheim. DMs sehen verdeckte Stellen abgedunkelt und können mit **Spieleransicht** prüfen, was Spieler sehen. Verdecktes wird schon im Bot übermalt und nie an Spieler geschickt.
- Eine Karte löschen dürfen Moderatoren und wer sie angelegt hat.

Der Bot behält die Originaldatei und zerlegt sie zusätzlich in verlustfreie Kacheln und Zoomstufen. Das braucht zusammen etwa das 2,5-Fache der Originaldatei.

## KI

Fragen darf jeder, Befehle geben nur Administratoren. Der Bot erkennt an der Discord-ID, wer schreibt. Von allein fragt er die KI nie: Jede Anfrage beginnt mit einem Klick.

**Einrichten (Betreiber).** Den Bot stoppen und den Anbieter eintragen. Der Befehl fragt nach Tresor-Passphrase, Adresse, Modell und Schlüssel, testet die Verbindung mit einer kurzen Frage und speichert alles verschlüsselt in `ai.toml`:

```bash
westmarch ai setup
```

| Anbieter | Adresse |
|---|---|
| Anthropic | `https://api.anthropic.com/v1` |
| OpenAI | `https://api.openai.com/v1` |
| Google Gemini | `https://generativelanguage.googleapis.com/v1beta/openai` |
| OpenRouter | `https://openrouter.ai/api/v1` |
| Ollama auf demselben Computer | `http://localhost:11434/v1` |
| Andere, die das Protokoll von OpenAI sprechen | Adresse bis vor `/chat/completions` |

Den Namen des Modells nennt der Anbieter. Schlüssel und Kosten sind Sache des Betreibers; ein Abo für eine Chat-App enthält meist keinen Schlüssel. Danach den Bot starten und unter **Einstellungen** die KI einschalten. `westmarch ai remove` löscht Anbieter und Schlüssel.

**Fragen.** `/westmarch` → **KI** → **Frage stellen**. Die KI bekommt dazu veröffentlichte Regeln, offene und laufende Quests, die eigenen Charaktere, sichtbare Angebote im Shop und öffentliche Einträge der Kampagnen. Verborgene Warnungen, Anmeldungen, Notizen und Entwürfe bleiben im Bot, ebenso Namen und IDs aus Discord. Eine Antwort ist immer nur Text und kann nichts verändern. Jede Frage steht für sich; frühere kennt die KI nicht.

**Befehle.** Nur Administratoren, in Discord oder auf der Webseite im lokalen Netzwerk. Die KI macht aus dem Text einen Vorschlag, der vollständig angezeigt wird. Erst **So ausführen** ändert etwas; der Vorschlag gilt 15 Minuten und nur einmal. Möglich sind:

- eine Regel oder eine Quest als Entwurf anlegen,
- Gegenstände in den Katalog aufnehmen, zum Beispiel aus einer eingefügten Liste, und im Shop anbieten,
- Funktionen ein- und ausschalten,
- ein Modul von GitHub installieren. Adresse und SHA-256-Prüfsumme müssen im Befehl stehen. Das Modul bleibt aus, bis du unter **Module verwalten** gesehen hast, was es darf.

Rechte, Währungen, Konten und XP kann die KI nicht ändern.

**Limits.** 20 Anfragen je Person und 200 für alle am Tag (UTC), Befehle zählen mit. Ändern unter **KI** → **Limits**.

Gut zu wissen:

- Die Fragen und die genannten Daten gehen an den Anbieter; es gelten seine Bedingungen. Wer das nicht möchte, nimmt ein Modell auf einem eigenen Computer. Ein Raspberry Pi ist dafür meist zu langsam, ein stärkerer Computer im Heimnetz geht auch: `http://192.168.…:11434/v1`.
- Passen nicht alle Daten in die Frage, wählt der Bot die passendsten aus und sagt der KI, dass etwas fehlt. Modelle auf dem eigenen Computer brauchen Platz für etwa 8000 Token Eingabe; Ollama hat ohne große Grafikkarte nur 4000 vorgesehen und wird deshalb so gestartet: `OLLAMA_CONTEXT_LENGTH=16000 ollama serve`.
- Eine Antwort darf fünf Minuten dauern. Auf der Webseite im Internet endet die Verbindung schon nach 90 Sekunden ohne Antwort.

## Sichern und umziehen

**Automatisch.** Unter **Einstellungen** → optionale Funktionen „Automatische Sicherungen“ wählen, oder schon bei der Einrichtung. Der Bot sichert dann täglich im laufenden Betrieb und behält die neuesten 14. Häufigkeit und Anzahl ändern Administratoren unter `/westmarch` → **Sicherungen**; dort geht auch **Jetzt sichern**. Klappt eine Sicherung nicht, steht es dort und, falls eingestellt, im Kanal für Moderatoren.

Eine Sicherung enthält Gemeinschaftsdaten, Karten, Module und die Konfiguration. Kartenbilder werden nur einmal gespeichert, egal wie viele Sicherungen es gibt; sie brauchen also noch einmal so viel Platz wie der Ordner `maps`.

**Auf einen anderen Datenträger.** Ohne Weiteres liegen die Sicherungen im Ordner `backups` im Datenverzeichnis. Das hilft bei Versehen, aber nicht, wenn die SD-Karte kaputtgeht. Besser ist ein USB-Stick:

1. Den Stick fest einbinden und darauf einen Ordner anlegen, zum Beispiel `/media/usb/westmarch`. Der Bot legt diesen Ordner absichtlich nicht selbst an, damit nichts auf der SD-Karte landet, wenn der Stick fehlt.
2. Dem Bot den Ordner nennen, mit der Umgebungsvariable `WESTMARCH_BACKUP_DIR`. Beim automatischen Start gehört die Zeile `WESTMARCH_BACKUP_DIR=/media/usb/westmarch` in `/etc/westmarch.env`, und in `westmarch.service` kommt der Ordner zusätzlich hinter `ReadWritePaths=`. Mit einem Minus davor (`-/media/usb/westmarch`) startet der Bot auch ohne Stick.

**Zurückholen.** Den Bot stoppen, dann:

```bash
westmarch data restore                        # zeigt die vorhandenen Sicherungen
westmarch data restore 2026-12-27_03-00-00    # Uhrzeit in UTC
```

Vorher sichert der Bot den jetzigen Stand, damit du auch wieder zurückkannst. Token, Passphrase und Module bleiben, wie sie sind. Liegen die Sicherungen woanders, muss `WESTMARCH_BACKUP_DIR` auch im Terminal gesetzt sein; statt des Namens geht auch der Pfad zum Ordner einer Sicherung.

**Auf ein neues Gerät.** `westmarch init` ausführen und dann `westmarch data restore` mit dem Pfad der Sicherung. Hier kommen auch Token, Module und KI-Anbieter mit; es gilt die alte Passphrase. Den Bot auf dem alten Gerät vorher beenden.

Lässt sich `westmarch.redb` nicht mehr öffnen, obwohl der Bot gestoppt ist, die Datei umbenennen und dann die Sicherung zurückholen.

**Von Hand.** Bei gestopptem Bot:

```bash
westmarch data backup                    # wie die automatische Sicherung
westmarch data export sicherung.jsonl    # nur die Gemeinschaftsdaten, ohne Bilder
westmarch data import sicherung.jsonl    # nur in eine Instanz ohne Daten
westmarch data check-maps                # Kartenbilder mit ihren Prüfsummen vergleichen
```

Export und Sicherungen enthalten persönliche Angaben als lesbaren Text, also geschützt aufbewahren. Token, KI-Schlüssel und die Adresse eines Datenbankservers sind in Sicherungen nur verschlüsselt enthalten, im Export gar nicht.

## Gefahrlos ausprobieren

Eine Kopie des Bots auf einem Testserver zeigt, was eine Einstellung bewirkt, ohne dass die Gemeinschaft etwas merkt.

1. In Discord einen eigenen Testserver anlegen und denselben Bot dorthin einladen. Ist er noch nicht dort, zeigt der nächste Schritt den Link dazu.
2. Den Bot stoppen und die Kopie anlegen. Der Befehl fragt nach der Passphrase und der ID des Testservers:

   ```bash
   westmarch test-copy westmarch-test
   ```

3. Den Bot wieder starten und daneben die Kopie: `westmarch --data-dir westmarch-test run`. Es gilt dieselbe Passphrase.

Die Kopie enthält Charaktere, Quests, Konten, Karten, Module und den KI-Anbieter. Sie vergisst alles, was zum echten Server führt: Kanäle, Rollen, verteilte Rechte, veröffentlichte Beiträge, wartende Nachrichten, die Webseite im Internet, erlaubte Portale und die Einstellungen der Module. Private Nachrichten verschickt sie nie; sie erscheinen im Hauptmenü auf dem Testserver. Dort steht auch, dass es ein Test ist.

Fragen an die KI kosten in der Kopie genauso viel. Ist der Test vorbei, die Kopie beenden und den Ordner löschen. Ein neuer Test braucht einen neuen Ordner.

## Daten auf einem PostgreSQL-Server

Die lokale Datei reicht für fast alle und braucht keine Einrichtung. PostgreSQL lohnt sich, wenn du ohnehin einen Datenbankserver hast, ihn von dort sichern willst oder ein eigenes Portal die Daten lesen soll.

1. Auf dem Server eine leere Datenbank und einen Benutzer anlegen, der darin Tabellen anlegen darf. Jeder Bot braucht eine eigene Datenbank.
2. Den Bot stoppen und die Daten [sichern](#sichern-und-umziehen).
3. Umziehen. Der Befehl fragt nach Tresor-Passphrase und Adresse, zum Beispiel `postgresql://westmarch:PASSWORT@db.example.org/westmarch`:

   ```bash
   westmarch data to-postgres
   ```

4. Den Bot wieder starten. `westmarch doctor` zeigt, wo die Daten liegen, und prüft mit `--online` auch die Verbindung.

Der Bot kopiert alles, vergleicht die Kopie mit dem Original und schaltet erst danach um. Die alte Datei bleibt als `westmarch-old-1.redb` erhalten. Die Adresse mit dem Passwort liegt verschlüsselt in `database.toml`, mit derselben Passphrase wie der Token.

- **Zurück zur Datei:** `westmarch data to-file`. Die Kopie auf dem Server bleibt liegen.
- **Neues Gerät:** Liegen die Daten schon auf dem Server, übernimmt `westmarch data to-postgres --existing` sie, ohne etwas zu kopieren.
- **Verschlüsselung:** Zu anderen Computern verbindet sich der Bot nur verschlüsselt und mit geprüftem Zertifikat. Hat dein Anbieter eine eigene Zertifizierungsstelle, gib deren Datei mit `SSL_CERT_FILE=/pfad/ca.pem` an, auch beim Starten des Bots. Im eigenen Netz lässt sich die Verschlüsselung mit `?sslmode=disable` am Ende der Adresse abschalten.
- **Nur ein Bot:** Startet ein zweiter mit derselben Datenbank, kann der erste nichts mehr speichern und meldet das im Terminal.
- **Ausfall des Servers:** Ansehen geht weiter, Ändern nicht. Ist der Server wieder da, geht es ohne Neustart weiter.
- **Andere Programme** dürfen die Tabelle `westmarch_records` lesen (Schlüssel und JSON), aber bei laufendem Bot nichts darin ändern, denn er merkt es nicht. Sie enthält persönliche Angaben; für Portale ist die [Schnittstelle](portal.md) meist besser, weil sie Rechte prüft.
- Die Bilder der Karten und die Module bleiben auf dem Gerät des Bots.
