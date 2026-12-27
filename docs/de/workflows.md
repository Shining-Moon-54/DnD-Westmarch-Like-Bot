# Workflows: Quests, Charakterprüfung, Regelwerk und Kampagnen

[Übersicht](README.md) · [English](../en/workflows.md)

## Quests

1. DM erstellt eine Ausschreibung: Titel/Beschreibung, Startdatum und Uhrzeit, Zeitzone, erwartete Dauer, optionaler Levelbereich (nach Admin-Konfiguration), Minimum/Maximum an Spielern (DM zählt nicht), Anmeldeschluss, optionale Kampagne und Belohnungen. Button für Homebrew-Regeln und öffentliche Inhaltswarnungen; strukturierte Regelverweise.
2. Globales Serverminimum ist verbindlich. Ein Questminimum darunter oder ein Maximum unter dem effektiven Minimum ist unzulässig; Veröffentlichung automatisch ablehnen und Grund anzeigen. Alle übrigen Entscheidungen möglichst frei konfigurierbar.
3. Bot veröffentlicht im konfigurierten Kanal/Forum; interaktive Schaltflächen für Anmeldung/Annehmen, Ablehnen/Abmelden. Private Charakterauswahl aus eigenen zugelassenen Charakteren innerhalb der jeweils aktiven Levelgrenzen; konfigurierbare Mehrfachanmeldung/Warteliste. Website bietet denselben Prozess.
4. DM wählt Teilnehmer und zugehörige Charaktere manuell oder nutzt eine konfigurierte automatische Auswahl (z. B. Reihenfolge); Charakterwechsel mit Spielerzustimmung. Ausgewählte und nicht ausgewählte Nutzer erhalten private Nachricht mit individuell konfigurierbarem Text/Emoji. Bei blockierten DMs private Bot-Inbox/ephemere Abfrage; nie öffentliche persönliche Ablehnungen.
5. Mit Zustimmung mitgeteilte individuelle Grenzen werden nur den verantwortlichen DMs zugänglich gemacht; Abgleich vor Beginn, Anpassung/Rücktritt ermöglichen. Keine automatische Ablehnung aufgrund von Triggerangaben.
6. Am Anmeldeschluss und erneut beim Start bestätigte eindeutige Spieler zählen. Effektives Minimum = Maximum aus Server- und Questminimum. Unter Minimum kein Start, automatische Absage, sofern vorher nicht korrekt verschoben. DM nicht mitzählen. Status und private Benachrichtigung aktualisieren.
7. Gegebenenfalls Foundry-Export für die bestätigten Teilnehmer. Nach Durchführung tatsächliche Teilnahme und individuelle/gemeinsame Belohnungen bestätigen. Spielerbelohnungen und davon getrennte DM-Belohnungen (XP, frei definierte account- oder charaktergebundene Währungen, Gegenstände und Freischaltungen) entsprechend der aktiven Module transaktionssicher und genau einmal buchen. DM-XP und an DMs vergebene Währungen werden zunächst dem Account zugeordnet; Regeln siehe [Wirtschaft](wirtschaft.md). Änderungen per Gegenbuchung; Historie bewahren.

### Verbindliche Levelgrenzen bei der Anmeldung

**Optional aktivierbar:** Administratoren können die Mindest- und Höchstlevelprüfung in der Quest-Modulverwaltung unabhängig voneinander ein- oder ausschalten (Discord und optionales Webportal verwenden dieselbe serverseitige Einstellung). Sind beide ausgeschaltet, besteht keine Levelbeschränkung für die Questanmeldung. DMs können bei freigegebener Prüfung die jeweilige Grenze pro Quest festlegen oder leer lassen, sofern der Administrator dies erlaubt. Eine deaktivierte oder nicht gesetzte Grenze wird ignoriert; aktive Grenzen sind verbindlich und nicht durch DM-Auswahl umgehbar. Bei gleichzeitig gesetzten aktiven Grenzen muss das Minimum kleiner oder gleich dem Maximum sein.

- Jede aktive, festgelegte Unter- und Obergrenze ist inklusiv. Ein genau gefordertes Level wird als Minimum = Maximum dargestellt. Maßgeblich ist ausschließlich das bestätigte Gesamtlevel des gewählten Charakters, einschließlich Multiclassing; XP allein verändern die Zulässigkeit nicht.
- Charaktere unter einer aktiven Untergrenze oder über einer aktiven Obergrenze können nicht angemeldet werden. In Discord und Webportal werden sie als nicht auswählbar gekennzeichnet (mit Grund); der gemeinsame serverseitige Anwendungsfall prüft die Grenzen bei jeder Anmeldung und jedem Charakterwechsel erneut. Ungültige Anfragen werden abgebrochen, ohne Teilnehmer- oder Wartelistenplatz zu belegen. Keine Umgehung durch direkte API-Aufrufe, Mehrfachanmeldungen oder DM-Auswahl.
- Nach einem bestätigten Levelwechsel oder einer Änderung der Quest-Levelgrenzen bzw. der Admin-Prüfeinstellungen werden noch nicht begonnene Anmeldungen erneut geprüft; insbesondere bei Teilnehmerauswahl und unmittelbar vor Questbeginn. Nicht mehr zulässige Anmeldungen werden mit Grund abgebrochen, Plätze freigegeben und Spieler privat informiert. Ein zulässiger anderer eigener Charakter kann entsprechend Anmeldefrist und Auswahlverfahren neu angemeldet werden; kein automatischer Charakterwechsel. Bereits begonnene oder abgeschlossene Quests bleiben historisch unverändert.
- Beim Ausschalten einer Grenze werden Anmeldungen nicht wegen dieser Grenze abgebrochen; zuvor abgebrochene Anmeldungen werden nicht automatisch wiederhergestellt. Nur weiterhin zulässige bestätigte Spieler zählen für das effektive Questminimum. Die Regel betrifft die Teilnahme an der konkreten Quest, nicht die allgemeine Charakterfreigabe. Die Prüfung einschließlich Speicherung erfolgt konsistent, auch bei gleichzeitigen Anmeldungen, Level- oder Queständerungen.

Zustände beispielsweise: Entwurf, veröffentlicht, Auswahl, bestätigt, begonnen, abgeschlossen, abgesagt, archiviert. Zeitpunkte als UTC speichern und lokal anzeigen.

## XP-System und spielerinitiierter Levelaufstieg

D&D Beyond läuft im Milestone-Modus; ausschließlich der Bot verwaltet die servereigenen Erfahrungspunkte je Charakter. Questbelohnungen können vom Betreiber als Festwert pro Quest, Zeitwert (z. B. je bestätigte Spielstunde) oder Kombination definiert werden. Schwierigkeitsgrade haben frei definierbare Festwerte, Zuschläge oder Multiplikatoren; Vorschau und Bestätigung vor Auszahlungen. Dauerbasis, Rundung, Abrechnungseinheit und optionale individuelle Belohnungen sind konfigurierbar; bestätigte tatsächliche Dauer ist die vorgeschlagene Voreinstellung. Alle XP-Buchungen bleiben nachvollziehbar und idempotent.

DM-XP wird separat und charakterübergreifend auf dem DM-Account gesammelt. Eine erlaubte Zuweisung aus diesem Guthaben zu einem eigenen Charakter ist eine protokollierte, vom Betreiber konfigurierbare Aktion; sie startet keine Aufstiegsprüfung.

Pro Levelwechsel kann der Betreiber die benötigten XP einzeln festlegen oder mit einer konfigurierbaren, validierten Wachstumsformel berechnen. Eine Vorschau der gesamten Leveltabelle, Höchstlevel und versionierte Regeln verhindern unbemerkte Änderungen. Beispiel (nur illustrativ): Level 3 → 4 kostet 14 XP, 4 → 5 kostet 12 XP, 5 → 6 kostet 25 XP. Nicht verbrauchte XP bleiben bei Aufstieg erhalten; XP-Gutschriften lösen ausdrücklich keine automatische Aufstiegsprüfung, keinen automatischen Aufstieg und keine ungefragte Benachrichtigung aus.

### Charakterübersicht und Aufstiegsablauf

Das interaktive Discord-Panel (und optionales Webportal) zeigt Name, bestätigtes Level, Freigabestatus, Klassen, ggf. Rang und Charaktertode, XP-Saldo, Kosten des nächsten Levels und Fortschrittsbalken (z. B. 14/25 XP), Währungen, zugelassene Charakterdaten, Inventar, Kenntnisse/Sprachen und D&D-Beyond-Link. Module und Rechte bestimmen sichtbare Aktionen. Eigenständiges Design; das Beispiel Schicksalsweber dient nur der funktionalen Orientierung.

1. Spieler öffnet seinen Charakter und klickt ausdrücklich auf „Aufstieg prüfen“ (oder entsprechender Befehl/Web-Aktion).
2. Erst jetzt prüft der Bot bestätigtes Level, konfigurierte Levelkosten, verfügbaren XP-Saldo und ggf. Höchstlevel. Bei zu wenig XP zeigt er den fehlenden Betrag; nichts wird gebucht.
3. Bei ausreichenden XP kann der Spieler selbst den Aufstieg bestätigen/anstoßen; Bot registriert eine offene Aufstiegsberechtigung und informiert ihn privat: „Der Aufstieg muss manuell auf D&D Beyond (Milestone) durchgeführt werden. Der Bot verändert deinen Charakterbogen nicht.“ Keine Änderung des bestätigten Levels allein durch die Prüfung.
4. Nach manuellem Level-up stößt der Spieler Abgleich/JSON-Reimport bzw. bei nicht importiertem Charakter eine vorgesehene Bestätigung an. Erfolgreicher Abgleich und ggf. reguläre Charakterprüfung bestätigen den neuen Level. XP-Kosten werden im selben transaktionssicheren Vorgang genau einmal abgebucht; offene Anfragen und Wiederholungen dürfen keine Doppelbuchung erzeugen. Überschuss bleibt erhalten. Abbruch/Widerspruch hinterlässt nachvollziehbaren Status ohne unberechtigten Levelwechsel.
5. Aktive Level-Beschränkungen für Quests verwenden den bestätigten Level, nicht die bloße XP-Berechtigung. Keine ungefragte Prüfung durch Gutschrift, Scheduler oder Hintergrundjob.

Details wie Versionierung von bereits laufenden Anfragen und Umgang mit geänderten Schwellen werden vor Implementierung spezifiziert.

## Persönliche Grenzen

Account- und charakterspezifisch freiwillige Spielgrenzen: hart, weich, Vorwarnung, individuelle Hinweise. Spieler entscheiden über Freigabe, können Angaben bearbeiten, löschen und Teilnahme zurückziehen. Questbezogene Inhaltswarnungen sind öffentlich. Persönliche Angaben sind nicht öffentlich und werden nicht in Questberichte, Exporte, allgemeine Logs oder KI übernommen. Zugriff/Rechte siehe [Betrieb](betrieb.md).

## Charakterimport und Moderationsprüfung

D&D-Beyond-Referenz und vom Nutzer berechtigt bereitgestellte JSON-Daten in das eigene Modell importieren, Quellen/Versionen/IDs aufbewahren. Der bekannte interne Character Service (`https://character-service.dndbeyond.com/character/v5/character/{id}`) ist keine offiziell freigegebene öffentliche API. Automatisierter Zugriff nur mit entsprechender Erlaubnis; keine Umgehung von Zugriffsbeschränkungen. Entscheidung des Projektinhabers (25.12.2026): Für dieses private Projekt ist die Nutzung in Ordnung; ein kommerzielles Projekt müsste sie vorher klären. Der Abruf erfolgt nur auf Knopfdruck des Spielers beim Freigeben durch einen Moderator und einmal vor einer Session. [D&D Beyond Terms](https://www.dndbeyond.com/en/terms-conditions).

Import und Reimport vergleichen Volk, Klassen/Subklassen, Attributes/Fertigkeiten, HP, Talente, Zauber, Ausrüstung, Homebrew, Quellen und Levelvoraussetzungen. D&D-Beyond-Änderungen überschreiben keine serverseitig verdienten XP, Währungen oder genehmigte Gegenstände; der bestätigte Level wird im vorgesehenen spielerinitiierten Abgleich bzw. Prüfprozess aktualisiert.

Prüfbericht enthält **alle geprüften Einträge**, inklusive erlaubt, gesperrt, unbekannt und Begründung/Regel-ID/Version. Bot veröffentlicht geschützten Review-Post oder entsprechende Ansicht. Administrator/Moderator entscheidet: genehmigen, Ausnahme genehmigen, überarbeiten lassen, ablehnen. **Keine automatische Ablehnung des Charakters.** Versionierte Entscheidung protokollieren und später Änderungen gegenüber letztem genehmigten Stand anzeigen.

## Foundry / Schicksalsweber-kompatibler Transfer

Geplant: nach bestätigter Teilnehmerauswahl erhält der verantwortliche DM (erneut auf Anforderung) eine private Direktnachricht mit einem einzigen vollständigen kopierbaren Textblock in einem versionierten Format. Der DM kopiert ihn vollständig in ein einziges Eingabeformular in Foundry, bestätigt den Import, und Foundry übernimmt die Verarbeitung. Wenn die Discord-Nachrichtenlänge überschritten wird, eine einzelne vollständige Textdatei statt mehrerer zu kombinierender Fragmente anbieten. Enthalten: eigene Quest-ID, Questname, eindeutige Export-ID, bestätigte Discord-ID, Charaktername, D&D-Beyond-Charakter-ID bzw. freigegebener Charakterdatensatz. Nur an berechtigte DMs. Persönliche Grenzen, Tokens und unnötige Daten ausschließen.

Das bekannte SW-Importer-Prinzip verarbeitet Questnachrichten und unterstützt Foundry-Accounts, Zuordnung/Besitzrechte, Charakterimport/-aktualisierung und Begleiter. Vor dem Versprechen direkter Kompatibilität müssen wir tatsächlichen Parser und Format überprüfen. Für den vollständigen Ablauf muss ein kompatibles vorhandenes Foundry-Importformular nutzbar sein oder ein eigenes schlankes Foundry-Modul mit Einfügeformular bereitgestellt werden. Foundry validiert das Format, ordnet Accounts/Charaktere und Besitzrechte zu und importiert bzw. aktualisiert berechtigte Charaktere; Vorschau, Konfliktbehandlung und Wiederholschutz vorsehen. Keine Behauptung, dass ein kompatibler Export bereits existiert. D&D-Beyond-Import nur über berechtigte Wege.

## Regelwerk, Forum, Website

Eine kanonische, versionierte Datenquelle für öffentliche Serverregeln und getrennte geschützte Verwaltungsregeln. Regelwerke (2014/2024), erlaubte/gesperrte Bücher/Einträge, Homebrew, Sondergenehmigungen und technische Prüfkriterien verknüpfen. Entwürfe erst bei expliziter Veröffentlichung ausrollen. Vorherige Version und Änderungsprotokoll behalten. Interaktive Suche, Kategorien und Vor-/Zurück-Navigation direkt über Discord. Bot erstellt/verwaltet auf Wunsch Forum und Beiträge; gespeicherte IDs nutzen, vorhandene Posts aktualisieren, gelöschte eigene Posts rekonstruiert, Fehlversuche intern nachholen. Serverregelwerk im optionalen Webportal öffentlich ohne Login. Keine vollständige Kopie unlizenzierter kommerzieller Regelbücher; eigene Regeln, freigegebene Inhalte oder Quellenverweise.

## Kampagnen

Kampagnen sind serverweite Handlungsbögen, nicht an feste Gruppen oder DMs gebunden. Mehrere gleichzeitig aktive Kapitel/Questketten, gemeinsame Timeline, Weltzustand, NPCs/Fraktionen und Konsequenzen; Quests unterschiedlicher DMs/Spieler beeinflussen einander. Voraussetzungen/Freischaltungen dokumentieren, konkurrierende Weltzustandsänderungen prüfen. Öffentliche, teilnehmerbezogene, DM-interne und private Notizen getrennt berechtigen. Questbelohnungen können nach Kampagnenregeln mit dem allgemeinen Fortschritt verknüpft oder getrennt gehalten werden.
