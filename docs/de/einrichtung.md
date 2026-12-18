# Einrichtung und Hosting (Entwurf)

[Übersicht](README.md) · [English](../en/setup.md)

Eine ausführbare Version existiert noch nicht. Dieses Dokument beschreibt den geplanten Assistenten.

## 1. Discord-Anwendung

1. Im [Discord Developer Portal](https://discord.com/developers/applications) eine eigene Anwendung erstellen.
2. Bot-Token beziehen. Niemals veröffentlichen, per Discord teilen oder ins Repository einchecken.
3. Serverinstallation (Guild Install) mit `bot` und `applications.commands` konfigurieren; der Assistent ermittelt Application-ID und generiert einen Installationslink mit nötigen Rechten.
4. Zum eigenen Discord-Server einladen. Die Installation muss durch einen berechtigten Serverbetreiber bestätigt werden.
5. Der Bot nutzt Gateway und REST, registriert die benötigten Slash-Befehle selbst und beschränkt sich auf den konfigurierten Server.

Nur benötigte Rechte/Intents anfordern. Kanal-, Rollen- und Forum-Rechte abhängig vom Modul. Discord-Foren erfordern Community-Funktionen; bei Nichtverfügbarkeit Umstellung erläutern oder Textkanal/Threads anbieten.

## 2. First Run

Der Core erstellt lokal eine leere `bootstrap.toml` (Vorlage: [bootstrap.example.toml](../../config/bootstrap.example.toml)). Der Token kann in einer zugriffsgeschützten Datei eingetragen werden; direkte verdeckte Eingabe soll alternativ möglich sein. Der Assistent validiert den Token, speichert ihn in geeignetem Systemgeheimnisspeicher, testet Wiederabruf und ersetzt den Klartextwert erst dann atomar durch eine Referenz. Den Token nie loggen. Eine gelöschte Klartextdatei ist nicht garantiert aus alten Backups/SSD-Blöcken verschwunden.

Schritte: Sprache, Discord-Zugang, Einladungslink, Serverauswahl, Rechte, Speicher, geheimen Zugang sichern, gewünschte Module, Kanäle/Rollen, abschließende Prüfung. Drei Modi: einzeln geführt, gruppiert bzw. automatische Abarbeitung vorhandener Konfiguration. Sicheren Fortschritt speichern und bei Abbruch fortsetzen; Vorschau und Bestätigung vor Discord-Strukturänderungen. Alle fakultativen Module standardmäßig aus.

Pro Funktion wählen: neuen Kanal erstellen, bestehenden geeigneten Kanal zuweisen, ohne eigenen Kanal betreiben (wo sinnvoll), Funktion deaktivieren. Kanaltypen/Rechte prüfen. IDs von Kategorien, Kanälen, Foren, Posts, Nachrichten und Rollen speichern; idempotente Wiederherstellung nur eigener Ressourcen. Fremde Kanäle/Rollen nicht unaufgefordert löschen oder bearbeiten.

Geplante Befehle (noch nicht ausführbar):
```text
westmarch setup --guided
westmarch setup --resume
westmarch setup --check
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

Die mitgelieferte Website muss ohne PHP/Node-Laufzeit beim Host funktionieren. Deployment-Adapter werden nur für geeignete Upload-/Deployment-APIs implementiert. Alternativ ZIP-Export, manueller Upload (SFTP/FTPS oder Host-Manager) oder eigene Website über REST. API muss für Nutzer erreichbar sein, wenn das Webportal aktiv ist; HTTPS, erlaubte Origins und Browser-Login separat konfigurieren. Im reinen Discord-Betrieb kein öffentlich erreichbarer Webserver erforderlich.

Referenzen: [Discord developer quickstart](https://docs.discord.com/developers/quick-start/getting-started), [Discord forums](https://support.discord.com/hc/en-us/articles/6208479917079-Forum-Channels-FAQ).
