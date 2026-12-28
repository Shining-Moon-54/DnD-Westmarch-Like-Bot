# Datenhaltung, Sicherheit und Betrieb

[Übersicht](README.md) · [English](../en/operations.md)

## Speicheradapter und automatische Einrichtung

Die Datenbank wird über einen gemeinsamen Speichervertrag angesprochen. Lokal: eingebetteter, transaktionssicherer Nicht-SQL-Speicher (redb ist Kandidat). Extern: PostgreSQL einschließlich kompatibler Dienste. Bei Erststart werden benötigte Core-Strukturen erstellt, Module bei Aktivierung migriert. Schema-Versionen und Indizes werden dokumentiert. Bei PostgreSQL sind zur Ersteinrichtung DDL-fähige Zugangsdaten erforderlich; ein gewöhnlicher öffentlicher REST-Schlüssel genügt nicht. Betrieb mit eingeschränktem Nutzer nach Setup.

### Wechsel der Datenhaltung

Eine versionierte neutrale Exportstruktur (JSON/JSONL und Manifest mit Prüfsummen) verbindet Adapter in beide Richtungen. Geplanter Ablauf: Vorschau, konsistente Sicherung, Schreibpause, Ziel initialisieren, Datensätze mit IDs/Beziehungen samt Historie übertragen, Anzahl/Prüfsummen/Integritätsregeln prüfen, dann atomar auf Ziel umschalten. Ursprungsdaten erhalten; Rollback bei Fehler. Keine stillen Verluste. Migration umfasst ausschließlich unser Datenmodell; externe Datenbanken werden nicht pauschal überschrieben. Medien getrennt übertragen oder referenzieren. Geheimnisse nicht unverschlüsselt exportieren.

## Zugangsdaten und Authentifizierung

- Token, DB-Passwörter, KI-Schlüssel und Hosting-Zugangsdaten ausschließlich serverseitig speichern/verarbeiten; Eingabe im lokalen Setup nur über authentifizierte und geschützte Verbindung, nie an das öffentliche Webportal ausliefern. Geschützter OS-Keyring bzw. Dienstgeheimnisse (Windows Credential Manager, Linux Secret Service/systemd, macOS Keychain oder verschlüsselter Speicher mit separatem Schlüssel).
- Strenge Dateiberechtigungen, keine Klartextwerte in Logs/Git/Website; sichere atomare Schreibvorgänge; keine Verschlüsselung mit ungeschütztem Schlüssel direkt neben den Daten. Bei Schlüsselverlust müssen Zugangsdaten neu bereitgestellt werden. Berechtigung und Rechte regelmäßig prüfen/rückgängig machen.
- Optionaler Weblogin: Bot erzeugt kryptografisch zufälligen, zeitlich begrenzten, einmaligen Code und zeigt ihn privat. Backend speichert Hash, prüft Ablauf/Nutzer/Server/Rollen und verbraucht Code atomar; begrenzt Fehlversuche, stellt widerrufbare Sitzung aus.
- HTTPS, geeignete geschützte Sitzungscookies bzw. ein nach Cross-Origin- und Browser-Test festgelegter sicherer Sitzungsmechanismus, CSRF-/XSS-Schutz, Origin-Allowlist. CORS ist keine Zugriffsberechtigung. Neue Sitzungen und sensible Aktionen verlangen aktuellen Serverzugriff. Kein Bot-Token im Browser. Öffentliches Regelwerk benötigt keine Anmeldung.
- Persönliche Trigger/Spielergrenzen gesondert zugriffsgeschützt und soweit verfügbar verschlüsselt, nur mit Freigabe und erforderlichem Zugriff an zuständige DMs. Kein allgemeiner Log, keine öffentlichen Posts, keine Foundry-Exporte und keine KI-Übertragung. Regelmäßige Prüfung und Löschmöglichkeit.

## Weltkarten und Medien

Originalbild unverändert aufbewahren. Beispiel: 20.000 × 12.000 px, Kernkacheln 2.048 × 2.048 px, überlappende Randbereiche (konfigurierbar, Ziel 2–4k Pixel). Ursprung oben links, nullbasierte Originalpixel, Halbintervall für Bounds. Bei 64 px gemeinsamer Überlappung (32 px Padding je Seite): Kachel 0 Kern x=[0,2048), Datei x=[0,2080); Kachel 1 Kern x=[2048,4096), Datei x=[2016,4128). Beide enthalten identische Pixel 2016 bis 2079. Kanten beschneiden und doppelte Pixel beim Zusammensetzen nicht überblenden. Pro Kachel: Karten-ID, Level, Zeile/Spalte, Kern- und Dateibounds in Originalkoordinaten, Dimensionen, Dateipfad, Prüfsumme. Koordinaten von Pins/Hexfeldern bleiben unverändert.

Verlustfreie Originalkacheln (PNG oder geeignetes verlustfreies WebP), erhaltener Alphakanal und relevante Farbmetadaten; Rekonstruktion gegen Originalpixel testen. Niedrigere Zoomstufen sind abgeleitete Ansichten, kein Ersatz für das Original. Nur sichtbare Kacheln laden, Cache und begrenzte parallele Dekodierung; große Karten stapelweise/streamend verarbeiten, nicht gesamten Raster ungeprüft im RAM laden. Discord zeigt Ausschnitte und Zoomnavigation, Web frei zoombare Karten. Schützen: DM-only-Ebenen, Fog of War, geheime Pins/Tiles nicht an Spieler ausliefern.

Dateien in lokalem oder S3-kompatiblem Speicher, DB enthält Metadaten und Zugriffsrechte. Öffentliche Dateien dürfen ausgeliefert werden, private benötigen autorisierte Abrufe. Optimierte Vorschauen getrennt halten.

## KI

**Teilweise umgesetzt:** [so benutzt man sie](gemeinschaft.md#ki). Es fehlen die Bearbeitung einzelner Vorschläge vor der Übernahme, freigegebene Quellen außerhalb des Bots und die Anzeige der verbrauchten Token.

KI-Rechte (Entscheidung des Projektinhabers, 27.12.2026): Es gibt im Bot zwei getrennte Pfade. Der Bot erkennt an der Discord-ID, wer schreibt, und prüft dessen aktuelle Rechte; Discord-Kanäle spielen dafür keine Rolle. **Nachfragen** darf jeder; dieser Pfad enthält keinerlei Funktion, die etwas verändert. **Befehle**, zum Beispiel ein Modul installieren, gehen nur im Admin-Pfad. Nur Administratoren können diese Freigaben anpassen.

Anbieterprofile mit Base-URL, Modell, geheimem Schlüssel und Fähigkeiten. Gemeinsame Schnittstelle für OpenAI-kompatible Chat Completions/Responses, native Anthropic Messages und Gemini, lokale Ollama/LM Studio/llama.cpp, Gateways wie OpenRouter; Protokollfähigkeiten testen. Nur Administratoren dürfen KI konfigurieren. Jeder Aufruf erfordert eine ausdrückliche Aktion einer Person mit serverseitiger Prüfung ihrer Rechte. Kein Hintergrundaufruf, keine automatische KI-Moderation, keine zeit- oder ereignisgesteuerten KI-Aufrufe. Deterministische Regelprüfungen bleiben KI-unabhängig. Freigegebene Quellen, Token-/Kosten-Limits, Timeout/Abbruch, keine ungefragte Anbieterweiterleitung. KI unterstützt Entwürfe, Lore, Berichte, Regelwerksfragen und auf ausdrückliche Administratoranfrage einen geschützten [Shop-/Katalogimport-Chat](wirtschaft.md#ki-gestützter-importassistent). KI-Ausgaben sind Entwürfe, die der Administrator ausdrücklich zur normalen validierten Speicherung freigibt. Kein Zugriff auf Geheimnisse oder persönliche Grenzen; keine eigenständigen administrativen Änderungen oder Auszahlungen.

## Wartungsmodule

| Modul | Verhalten |
|---|---|
| Backup ([fertig](gemeinschaft.md#sichern-und-umziehen)) | Zeitplan und manuell; konsistente DB/Medien, verschlüsselte/geschützte Sicherung, dokumentiertes Restore und Prüfprotokoll |
| Updater ([fertig](alpha.md#aktualisieren), auf Befehl des Betreibers) | Updates aus Releases prüfen, Prüfsummen/Authentizität validieren, Vorschau, Sicherung, Migration und Rollback; neue Module bleiben aus |
| Diagnose | Redigierte Logs, Gateway/API-/DB-Zustand, Ressourcenverbrauch, Fehlermeldungen mit konkreten Abhilfen |
| Testmodus ([fertig](gemeinschaft.md#gefahrlos-ausprobieren)) | Isolierte Testdaten und optional eigener Discord-Testserver; keine Live-Auszahlungen, Live-Nachrichten oder Änderungen an der Produktion |
| Mehrsprachigkeit | DE/EN, server- und ggf. nutzerspezifische Sprache; stabile Übersetzungsschlüssel |

Alle sind optional und bei Erstinstallation aus. Sicherheitskritische Core-Protokolle, sichere Schema-Migrationen und kontrollierte Fehlerbehandlung bleiben aktiv.

Referenzen: [OWASP Cryptographic Storage](https://cheatsheetseries.owasp.org/cheatsheets/Cryptographic_Storage_Cheat_Sheet.html), [OWASP Session Management](https://cheatsheetseries.owasp.org/cheatsheets/Session_Management_Cheat_Sheet.html), [OpenSeadragon custom tile sources](https://openseadragon.github.io/examples/tilesource-custom/).
