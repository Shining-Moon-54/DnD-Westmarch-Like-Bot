# Einrichtung und Hosting (Entwurf)

[Übersicht](README.md) · [English](../en/setup.md)

Dieses Dokument beschreibt den vollständigen **geplanten** Assistenten. Die tatsächlich ausführbaren Befehle und die reduzierte Konfiguration der ersten Core-Version stehen in [Alpha](alpha.md).

## 1. Discord-Anwendung

1. Im [Discord Developer Portal](https://discord.com/developers/applications) eine eigene Anwendung erstellen.
2. Bot-Token beziehen. Niemals veröffentlichen, per Discord teilen oder ins Repository einchecken.
3. Serverinstallation (Guild Install) mit `bot` und `applications.commands` konfigurieren; der Assistent ermittelt Application-ID und generiert einen Installationslink mit nötigen Rechten.
4. Zum eigenen Discord-Server einladen. Die Installation muss durch einen berechtigten Serverbetreiber bestätigt werden.
5. Der Bot nutzt Gateway und REST, registriert die benötigten Slash-Befehle selbst und beschränkt sich auf den konfigurierten Server.

Nur benötigte Rechte/Intents anfordern. Kanal-, Rollen- und Forum-Rechte abhängig vom Modul. Discord-Foren erfordern Community-Funktionen; bei Nichtverfügbarkeit Umstellung erläutern oder Textkanal/Threads anbieten.

## 2. First Run

Der Core erstellt lokal eine leere `bootstrap.toml` (reduzierte Alpha-Vorlage: [bootstrap.example.toml](../../config/bootstrap.example.toml)). Der Token kann in einer zugriffsgeschützten Datei eingetragen werden; direkte verdeckte Eingabe soll alternativ möglich sein. Der Assistent validiert den Token, speichert ihn in geeignetem Systemgeheimnisspeicher, testet Wiederabruf und ersetzt den Klartextwert erst dann atomar durch eine Referenz. Den Token nie loggen. Eine gelöschte Klartextdatei ist nicht garantiert aus alten Backups/SSD-Blöcken verschwunden.

Schritte: Sprache, Discord-Zugang, Einladungslink, Serverauswahl, Rechte, Speicher, geheimen Zugang sichern, gewünschte Module, Kanäle/Rollen, abschließende Prüfung. Drei Modi: einzeln geführt, gruppiert bzw. automatische Abarbeitung vorhandener Konfiguration. Sicheren Fortschritt speichern und bei Abbruch fortsetzen; Vorschau und Bestätigung vor Discord-Strukturänderungen. Alle fakultativen Module standardmäßig aus.

Pro Funktion wählen: neuen Kanal erstellen, bestehenden geeigneten Kanal zuweisen, ohne eigenen Kanal betreiben (wo sinnvoll), Funktion deaktivieren. Kanaltypen/Rechte prüfen. IDs von Kategorien, Kanälen, Foren, Posts, Nachrichten und Rollen speichern; idempotente Wiederherstellung nur eigener Ressourcen. Fremde Kanäle/Rollen nicht unaufgefordert löschen oder bearbeiten.

### Temporäre lokale Verwaltungswebseite

Der Core erkennt beim ersten Start geeignete private Netzwerkschnittstellen (IPv4 nach RFC 1918: 192.168/16, 10/8, 172.16/12; ggf. private IPv6-Adressen). Bei eindeutig geeigneter Schnittstelle startet er automatisch einen temporären lokalen Einrichtungsserver, beispielsweise unter `https://192.168.178.42:8088` (Beispieladresse und frei konfigurierbarer Port). Adresse und einmaliger Einrichtungscode werden ausschließlich auf der lokalen Konsole bzw. über eine geschützte lokale Datei angezeigt. Eine private IP allein bedeutet keine vertrauenswürdige Umgebung. Bei uneindeutiger Schnittstellenauswahl, Cloud- oder VPN-Betrieb sichere Voreinstellung auf Loopback und explizite Freigabe. Keine Portweiterleitung oder öffentliche Bindung automatisch anlegen.

Der Betreiber kann den Assistenten am PC, Smartphone oder Tablet im selben Netz nutzen, noch bevor der Discord-Token konfiguriert wurde. Dieselben Schritte, Vorschauen und Wiederaufnahme wie per CLI; Eingabe von Discord-, Datenbank- und anderen Zugangsdaten erst über authentifizierte, geschützte Verbindung (HTTPS mit überprüfbarem Zertifikat oder geschützter Tunnel). Kein Geheimnis in URL, Browser-Speicher, öffentliche API oder Logs. Zeitlich begrenzter Einrichtungscode, begrenzte Fehlversuche, Sitzungswiderruf und keine Adminfreigabe allein wegen LAN-Zugriff.

Nach der Einrichtung kann der Betreiber die lokale Verwaltungswebseite abschalten (empfohlener Standard: beenden), optional weiter betreiben oder später lokal per CLI erneut aktivieren. Abschalten beendet Listener und Sitzungen, ohne Bot, Datenbank oder öffentliches Webportal zu stoppen. Keine optionalen Module werden dadurch eingeschaltet.

Referenzen: [RFC 1918](https://datatracker.ietf.org/doc/html/rfc1918), [OWASP TLS](https://cheatsheetseries.owasp.org/cheatsheets/Transport_Layer_Security_Cheat_Sheet.html).

Geplante Befehle (noch nicht ausführbar):
```text
westmarch setup --guided
westmarch setup --resume
westmarch setup --check
westmarch setup --local-web
westmarch setup --stop-local-web
westmarch module list
westmarch module enable quests
westmarch module disable ai
westmarch config validate
westmarch diagnostics
```

## 3. Hostingmöglichkeiten

| Betriebsart | Bot/API | Daten | Website |
|---|---|---|---|
| Standalone | Eigener PC, Pi oder Server | Lokal | Nicht erforderlich |
| Hybrid | Eigener Pi/VPS | Lokal oder PostgreSQL | Optional statischer Freehost |
| Cloud | Geeigneter Rust-Host/VPS | PostgreSQL und optional Objektstorage | Beliebiger kompatibler Webspace |

Vorgesehene Auswahlprofile: [Cloudflare Pages](https://pages.cloudflare.com/), [InfinityFree](https://www.infinityfree.com/), [Vercel](https://vercel.com/), [Netlify](https://www.netlify.com/); Datenbank [Supabase](https://supabase.com/) oder [Neon](https://neon.com/); Medien [Cloudflare R2](https://developers.cloudflare.com/r2/) bzw. S3-kompatibel. Free-Tarife, Schlafmodi, Speicherlimits und Vertragsbedingungen ändern sich; vor Deployment prüfen. Der Anbieter muss nicht verwendet werden. Die Einrichtung erstellt keine externen Accounts ohne Betreiber.

Die mitgelieferte Website muss ohne PHP/Node-Laufzeit beim Host funktionieren. Deployment-Adapter werden nur für geeignete Upload-/Deployment-APIs implementiert. Alternativ ZIP-Export, manueller Upload (SFTP/FTPS oder Host-Manager) oder eigene Website mit frei gewähltem Framework, Sprache und Hosting über REST; nur der mitgelieferte statische Client muss ohne zusätzliche Host-Laufzeit auskommen. API muss für Nutzer erreichbar sein, wenn das Webportal aktiv ist; HTTPS, erlaubte Origins und Browser-Login separat konfigurieren. Im reinen Discord-Betrieb kein öffentlich erreichbarer Webserver erforderlich.

Referenzen: [Discord developer quickstart](https://docs.discord.com/developers/quick-start/getting-started), [Discord forums](https://support.discord.com/hc/en-us/articles/6208479917079-Forum-Channels-FAQ).
