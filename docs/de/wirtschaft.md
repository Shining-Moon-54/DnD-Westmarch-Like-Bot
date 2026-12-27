# Wirtschaft, Gegenstände, Shop, Handel und Auktionshaus

[Übersicht](README.md) · [English](../en/economy.md)

**Teilweise umgesetzt.** Währungen, Umtausch, Katalog, Shop, Inventar, Charakterplätze, Handel, Auktionshaus und Herstellung gibt es; [so benutzt man sie](gemeinschaft.md). Aus eingefügtem Text legt die [KI](gemeinschaft.md#ki) Gegenstände und Angebote an, nach Bestätigung durch einen Administrator. Geplant sind die in der [Roadmap](roadmap.md) genannten Lücken. Alle Wirtschaftsmodule sind optional und standardmäßig aus. Keine fest verdrahteten Währungsnamen, Beträge, Preislisten oder Umtauschkurse. Jeder Betreiber definiert diese vollständig selbst. Discord und optionales Webportal verwenden dieselben Anwendungsfälle und Rechte.

## Belohnungen und Guthaben

- Je Quest getrennte Belohnungsregeln für teilnehmende Spieler/Charaktere und verantwortliche DMs. Höhe, Schwierigkeit, Zeit-/Questmodell, Währungen und weitere Leistungen unabhängig konfigurierbar. Bei mehreren DMs Aufteilung/Anspruch explizit konfigurierbar; Auszahlung erst nach Abschluss/Bestätigung.
- Charakter-XP bleiben dem Charakter zugeordnet. DM-XP werden ausschließlich als charakterübergreifendes Guthaben des Accounts geführt. Optional kann der Betreiber die Zuweisung aus diesem Guthaben zu eigenen Charakteren erlauben; Ein- und Auszahlung werden nachvollziehbar gebucht, ohne Aufstiegsprüfung auszulösen.
- Währungen sind frei definierbar: stabile ID, Name, Symbol/Emoji, Anzeigepräzision, ganzzahlige kleinste Einheit, Regeln für Erwerb, Verwendung, Handel und Umtausch, Account- bzw. Charakterbindung.
- Spielerwährungen können accountweit oder charaktergebunden sein. DM-Belohnungen in Währungen werden stets accountweit zugewiesen; eine dafür vorgesehene Währung muss accountweite Guthaben unterstützen. Ein Transfer in charaktergebundene Guthaben ist nur über ausdrücklich konfigurierte Regeln möglich.
- DM-only-Währungen optional: Erwerb und Einlösung an definierte DM-/Berechtigungsregeln koppeln. Rollenentzug löscht Guthaben nicht; Einlöse-/Handelsberechtigungen bleiben konfigurierbar.
- Accountpanel zeigt charakterübergreifende Guthaben und DM-XP; Charakterpanel zeigt eigene XP und charakterbezogene Guthaben, ggf. verknüpften Accountbereich. Keine Kopie accountweiter Salden pro Charakter.

## Umtausch und Freischaltungen

- Betreiber definiert erlaubte Quell-/Zielwährungen, Richtung, feste Kurse, Leveltabellen oder validierte Berechnungsformeln, Rundung, Limits, Gebühren und ggf. Rollen-/Levelvoraussetzungen. Keine implizite Gegenrichtung und keine fest vorgegebenen Kurse.
- Wenn ein Kurs vom Charakterlevel abhängt oder das Zielguthaben charaktergebunden ist, wählt der Benutzer einen eigenen zulässigen Charakter; dessen bestätigter Level ist maßgeblich. Accountweite Zielguthaben bleiben accountweit.
- DM-only-Währung kann nach Konfiguration gegen andere Währungen, Gegenstände, zusätzliche Charakterslots, Freischaltungen oder weitere definierte Leistungen eingetauscht werden. Slots sind Accountberechtigungen, nicht Gegenstände eines einzelnen Charakters.
- Vor Abschluss Ergebnis, Zielkonto, Preis und mögliche Gebühren anzeigen. Regeln versionieren; Vorgang mit aktueller Berechtigung und Guthaben bestätigen. Abbuchung/Zubuchung und ggf. Freischaltung in einer Transaktion. Wiederholungen und gleichzeitige Anfragen dürfen kein doppeltes Ausgeben/Erhalten erlauben.

## Gegenstandskatalog und Shop

Der Betreiber erstellt und pflegt einen servereigenen Gegenstandskatalog mit stabilen IDs, Kategorien, Quelle/Regelwerksversion, Seltenheit, Bestand, Handelseignung, Beschränkungen, Beschreibungen soweit berechtigt und Preisdefinitionen. Gegenstandsdaten sind getrennt von Shopangeboten und tatsächlichem Inventar.

- Katalog unterstützt regelkonforme Gegenstände, erlaubte Homebrew-Einträge, manuelle Eingaben, strukturierte Dateiimporte und Anbieteradapter.
- D&D-Beyond-Item-API als optionaler Adapter, nur soweit eine offiziell freigegebene oder anderweitig autorisierte Schnittstelle tatsächlich verfügbar ist. Eine öffentlich zugängliche offiziell unterstützte Item-API ist derzeit nicht bestätigt; nicht auf interne Endpunkte oder Umgehung von Zugriffsbeschränkungen verlassen.
- Frei lizenzierte SRD-Daten (SRD 5.1/5.2, CC BY 4.0 mit erforderlicher Quellenangabe) dienen als mögliche Basis, unabhängig von D&D Beyond. Weitere Quellen nur mit ausreichenden Rechten. Quellreferenzen und Lizenzinformationen dokumentieren; keine pauschale Übernahme geschützter kommerzieller Kataloge.
- API-Importadapter mit konfigurierbarem Endpunkt, sicher gehaltenen Schlüsseln, Mapping in das gemeinsame Katalogformat, Vorschau, Duplikaterkennung anhand stabiler Quellen-IDs, Fehlerprotokoll und erneuter Abgleich. Zusätzlich manuelles Formular, Text-/CSV-/JSON-Import und Plugin-Schnittstelle. Keine Pflicht zur KI oder zu einem externen Anbieter.
- Quelle mit eindeutigem Preis: Übernahme als Vorschlag bzw. per ausdrücklich konfigurierter Preisregel in eine vom Betreiber ausgewählte Währung. Fehlende Preise oder Preisbereiche: berechtigte Administratoren/Moderatoren legen exakte Preise und akzeptierte frei definierte Währungen manuell fest. Mehrere Angebote für denselben Gegenstand sind möglich. Quellpreis wird nicht als ungeprüfter endgültiger Verkaufspreis behandelt; lokale Preise bleiben bei Quellupdates erhalten.
- Shopangebote für Gegenstände, Accountfreischaltungen, Charakterslots und weitere konfigurierbare Leistungen. Preis/Währung, ggf. Kombination, Bestand, Kauf-/Level-/Rollengrenzen, Kaufmenge, Sichtbarkeit und Verfügbarkeit frei konfigurierbar. Kaufvorschau, Auswahl eines zulässigen Zielcharakters wo nötig, Prüfung der Voraussetzungen, atomare Abbuchung und Zustellung/Freischaltung. Rückabwicklung durch berechtigte Aktionen, keine heimliche Guthabenkorrektur.

## KI-gestützter Importassistent

Optionaler Admin-Chat in Discord und Web-Verwaltung, nur nach Aktivierung des KI-Moduls und expliziter Freigabe des jeweiligen Bereichs. Ausschließlich Administratoren können dort eine aktive KI-Anfrage auslösen.

- Admin fügt die ihm zur Verwendung berechtigten Informationen per Text, strukturierten Daten, Datei oder erlaubter Quellenreferenz ein; kann einen Katalog- oder Shopimport anfordern.
- KI wertet Eingabe aus und erzeugt strukturierte **Entwürfe** für Gegenstände/Angebote (Felder, Quellen, vorgeschlagene Preise, Einschränkungen, fehlende/mehrdeutige Angaben). Keine erfundenen Quellen, Werte oder Währungen als bestätigte Fakten übernehmen; Preisbereiche ohne festgelegte Regel bleiben zur Konfiguration offen.
- Entwürfe im Vergleich mit vorhandenem Katalog anzeigen; Admin kann Einträge bearbeiten, auswählen, gesammelt bestätigen oder verwerfen. Nach aktiver Bestätigung speichert der reguläre serverseitig validierte Import-/Shop-Use-Case die Einträge. Keine autonome Veröffentlichung, Preisänderung, Guthabenbuchung oder Rechtevergabe durch die KI.
- Daten aus externen Quellen als nicht vertrauenswürdige Eingabedaten behandeln, kein Ausführen enthaltener Anweisungen. Geheimnisse, personenbezogene Spielgrenzen und unnötige private Daten niemals an das KI-Modell übermitteln. Quellenzugriff und Importrechte prüfen. Normaler API-/Dateiimport und manuelle Shopverwaltung funktionieren vollständig ohne KI.

## Direkter Handel

Separat aktivierbar. Der Betreiber legt zulässige handelbare Währungen/Gegenstände, Rollen, Limits, Empfänger und Gebühren frei fest. Käufer/Verkäufer bestätigen Angebot, Güter und Guthaben werden bei Abschluss atomar übertragen; Gegenstände nicht doppelt verkaufen. Nur berechtigte Gegenstände und erlaubte Angebote verwenden.

**Handel zwischen Charakteren desselben Benutzeraccounts ist standardmäßig gesperrt.** Eine eigenständige Einstellung erlaubt dem Betreiber dies bei Bedarf ausdrücklich, unabhängig von der Aktivierung des Handelsmoduls. Prüfe stabile Benutzer-/Eigentümer-IDs, nicht Anzeigenamen oder Charakter-IDs. Keine Umgehung durch Account-/Charakterguthaben im selben Handelsgeschäft. Erlaubte DM-XP-Zuweisung, regelkonformer Umtausch und Shopkauf bleiben separate Anwendungsfälle.

## Auktionshaus

Eigenes optionales Modul, besonders für größere Server. Unabhängig vom direkten Handelsmodul aktivierbar; erforderliche Inventar-/Wirtschaftsabhängigkeiten ausdrücklich bestätigen.

- Spieler können zugelassene Gegenstände anbieten, Startpreis, akzeptierte Währung, Dauer und ggf. Sofortkauf innerhalb konfigurierter Grenzen festlegen. Betreiber entscheidet über erlaubte Auktionsformen, Gebotsschritte, Gebühren, Limits, Kaufbedingungen und Laufzeiten.
- Einstellen reserviert den Gegenstand. Gebote reservieren erforderliches Guthaben; bei Überbietung/Freigabe/Abbruch Reservierungen korrekt lösen. Sofortkauf, Zuschlag und Ablauf transaktionssicher verarbeiten, Verkäuferguthaben und Käuferinventar genau einmal aktualisieren. Unverkaufte Gegenstände an Verkäufer zurückgeben.
- Dasselbe Benutzerkonto darf standardmäßig nicht auf eigene Angebote bieten oder diese kaufen, auch mit einem anderen Charakter. Eigenständige Einstellung für das Auktionshaus erlaubt eine bewusste Änderung unabhängig vom direkten Handel; serverseitig sowohl Eigentümer als auch Käufer prüfen.
- Suche und Filter, Angebots-/Gebotshistorie, private Benachrichtigungen, Moderationsrechte, kontrollierte Stornierung und nachvollziehbare Gegenbuchungen.
- Gleichzeitige Gebote, Sofortkäufe, Ablauf, Neustarts und Wiederholungen dürfen keine doppelte Abwicklung, negativen unzulässigen Salden oder verschwundenen Güter verursachen. Vor Deaktivierung offene Auktionen sicher abschließen oder ausdrücklich stornieren und alle Reservierungen freigeben.

## Quellen

- [Offizielles D&D System Reference Document](https://www.dndbeyond.com/srd) und dessen Lizenz-/Attributionsbedingungen.
- [D&D Beyond Nutzungsbedingungen](https://www.dndbeyond.com/en/terms-conditions); [frühere offizielle Mitarbeiterantwort zur fehlenden öffentlichen API](https://www.dndbeyond.com/forums/d-d-beyond-general/d-d-beyond-feedback/148262-can-i-use-the-api-for-free). Aktuelle Freigaben vor jeder Integration prüfen.
