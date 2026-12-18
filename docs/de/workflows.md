# Workflows: Quests, Charakterprüfung, Regelwerk und Kampagnen

[Übersicht](README.md) · [English](../en/workflows.md)

## Quests

1. DM erstellt eine Ausschreibung: Titel/Beschreibung, Startdatum und Uhrzeit, Zeitzone, erwartete Dauer, Levelbereich, Minimum/Maximum an Spielern (DM zählt nicht), Anmeldeschluss, optionale Kampagne und Belohnungen. Button für Homebrew-Regeln und öffentliche Inhaltswarnungen; strukturierte Regelverweise.
2. Globales Serverminimum ist verbindlich. Ein Questminimum darunter oder ein Maximum unter dem effektiven Minimum ist unzulässig; Veröffentlichung automatisch ablehnen und Grund anzeigen. Alle übrigen Entscheidungen möglichst frei konfigurierbar.
3. Bot veröffentlicht im konfigurierten Kanal/Forum; interaktive Schaltflächen für Anmeldung/Annehmen, Ablehnen/Abmelden. Private Charakterauswahl aus eigenen zugelassenen Charakteren; konfigurierbare Mehrfachanmeldung/Warteliste. Website bietet denselben Prozess.
4. DM wählt Teilnehmer und zugehörige Charaktere manuell oder nutzt eine konfigurierte automatische Auswahl (z. B. Reihenfolge); Charakterwechsel mit Spielerzustimmung. Ausgewählte und nicht ausgewählte Nutzer erhalten private Nachricht mit individuell konfigurierbarem Text/Emoji. Bei blockierten DMs private Bot-Inbox/ephemere Abfrage; nie öffentliche persönliche Ablehnungen.
5. Mit Zustimmung mitgeteilte individuelle Grenzen werden nur den verantwortlichen DMs zugänglich gemacht; Abgleich vor Beginn, Anpassung/Rücktritt ermöglichen. Keine automatische Ablehnung aufgrund von Triggerangaben.
6. Am Anmeldeschluss und erneut beim Start bestätigte eindeutige Spieler zählen. Effektives Minimum = Maximum aus Server- und Questminimum. Unter Minimum kein Start, automatische Absage, sofern vorher nicht korrekt verschoben. DM nicht mitzählen. Status und private Benachrichtigung aktualisieren.
7. Gegebenenfalls Foundry-Export für die bestätigten Teilnehmer. Nach Durchführung tatsächliche Teilnahme und individuelle/gemeinsame Belohnungen bestätigen. XP, Gold und andere Währungen/Items entsprechend der aktiven Module transaktionssicher und genau einmal buchen. Änderungen per Gegenbuchung; Historie bewahren.

Zustände beispielsweise: Entwurf, veröffentlicht, Auswahl, bestätigt, begonnen, abgeschlossen, abgesagt, archiviert. Zeitpunkte als UTC speichern und lokal anzeigen.

## Persönliche Grenzen

Account- und charakterspezifisch freiwillige Spielgrenzen: hart, weich, Vorwarnung, individuelle Hinweise. Spieler entscheiden über Freigabe, können Angaben bearbeiten, löschen und Teilnahme zurückziehen. Questbezogene Inhaltswarnungen sind öffentlich. Persönliche Angaben sind nicht öffentlich und werden nicht in Questberichte, Exporte, allgemeine Logs oder KI übernommen. Zugriff/Rechte siehe [Betrieb](betrieb.md).

## Charakterimport und Moderationsprüfung

D&D-Beyond-Referenz und vom Nutzer berechtigt bereitgestellte JSON-Daten in das eigene Modell importieren, Quellen/Versionen/IDs aufbewahren. Der bekannte interne Character Service (`https://character-service.dndbeyond.com/character/v5/character/{id}`) ist keine offiziell freigegebene öffentliche API. Automatisierter Zugriff nur mit entsprechender Erlaubnis; keine Umgehung von Zugriffsbeschränkungen. [D&D Beyond Terms](https://www.dndbeyond.com/en/terms-conditions).

Import und Reimport vergleichen Volk, Klassen/Subklassen, Attributes/Fertigkeiten, HP, Talente, Zauber, Ausrüstung, Homebrew, Quellen und Levelvoraussetzungen. D&D-Beyond-Änderungen überschreiben keine serverseitig verdienten XP, Level, Währungen oder genehmigte Gegenstände.

Prüfbericht enthält **alle geprüften Einträge**, inklusive erlaubt, gesperrt, unbekannt und Begründung/Regel-ID/Version. Bot veröffentlicht geschützten Review-Post oder entsprechende Ansicht. Administrator/Moderator entscheidet: genehmigen, Ausnahme genehmigen, überarbeiten lassen, ablehnen. **Keine automatische Ablehnung des Charakters.** Versionierte Entscheidung protokollieren und später Änderungen gegenüber letztem genehmigten Stand anzeigen.

## Foundry / Schicksalsweber-kompatibler Transfer

Geplant: nach Teilnehmerentscheidung versionierten Export als JSON und kopierbaren Discord-Text anbieten, ggf. segmentiert. Enthalten: eigene Quest-ID, Questname, eindeutige Export-ID, bestätigte Discord-ID, Charaktername, D&D-Beyond-Charakter-ID bzw. freigegebener Charakterdatensatz. Nur an berechtigte DMs. Persönliche Grenzen, Tokens und unnötige Daten ausschließen.

Das bekannte SW-Importer-Prinzip verarbeitet Questnachrichten und unterstützt Foundry-Accounts, Zuordnung/Besitzrechte, Charakterimport/-aktualisierung und Begleiter. Vor dem Versprechen direkter Kompatibilität müssen wir tatsächlichen Parser und Format überprüfen. Eigener Foundry-Importer später optional. Keine Behauptung, dass ein kompatibler Export bereits existiert. D&D-Beyond-Import nur über berechtigte Wege.

## Regelwerk, Forum, Website

Eine kanonische, versionierte Datenquelle für öffentliche Serverregeln und getrennte geschützte Verwaltungsregeln. Regelwerke (2014/2024), erlaubte/gesperrte Bücher/Einträge, Homebrew, Sondergenehmigungen und technische Prüfkriterien verknüpfen. Entwürfe erst bei expliziter Veröffentlichung ausrollen. Vorherige Version und Änderungsprotokoll behalten. Interaktive Suche, Kategorien und Vor-/Zurück-Navigation direkt über Discord. Bot erstellt/verwaltet auf Wunsch Forum und Beiträge; gespeicherte IDs nutzen, vorhandene Posts aktualisieren, gelöschte eigene Posts rekonstruiert, Fehlversuche intern nachholen. Serverregelwerk im optionalen Webportal öffentlich ohne Login. Keine vollständige Kopie unlizenzierter kommerzieller Regelbücher; eigene Regeln, freigegebene Inhalte oder Quellenverweise.

## Kampagnen

Kampagnen sind serverweite Handlungsbögen, nicht an feste Gruppen oder DMs gebunden. Mehrere gleichzeitig aktive Kapitel/Questketten, gemeinsame Timeline, Weltzustand, NPCs/Fraktionen und Konsequenzen; Quests unterschiedlicher DMs/Spieler beeinflussen einander. Voraussetzungen/Freischaltungen dokumentieren, konkurrierende Weltzustandsänderungen prüfen. Öffentliche, teilnehmerbezogene, DM-interne und private Notizen getrennt berechtigen. Questbelohnungen können nach Kampagnenregeln mit dem allgemeinen Fortschritt verknüpft oder getrennt gehalten werden.
