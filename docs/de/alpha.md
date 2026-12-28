# Alpha 0.1.0-alpha.3

[English](../en/alpha.md) · [Übersicht](README.md) · [Geplante Funktionen](roadmap.md)

Dies ist eine Testversion, keine produktionsreife Westmarch-Verwaltung. Der vollständige fachliche Umfang bleibt in den Planungsdokumenten erhalten.

## Installation und Start

Voraussetzung für den Quellcode-Build: aktueller stabiler Rust-Toolchain mit Cargo (lokal getestet mit Rust 1.100.1). Eine native Linux-x86_64-Entwicklungsumgebung wurde bereits zum Kompilieren und für Offline-Tests verwendet. Andere Plattformen müssen die CI-Tests tatsächlich bestehen; die Build-Matrix ist keine Kompatibilitätsgarantie.

```bash
cargo build --locked --release -p westmarch
./target/release/westmarch --help
./target/release/westmarch init
```

Unter Windows heißt das Programm `westmarch.exe`. Die vorgefertigten ZIP-Pakete der Build-Pipeline enthalten die ausführbare Datei und Lizenz. Bei Bedarf lässt sich das Laufzeitverzeichnis mit `--data-dir /pfad/zur/instanz` ändern; der Standard ist `./westmarch-data`. Dieselbe Option vor jedem Befehl für dieselbe Instanz benutzen. Nur vertrauenswürdige lokale Benutzer dürfen das Datenverzeichnis lesen/schreiben.

## Eigene Discord-Anwendung

1. Im [Discord Developer Portal](https://discord.com/developers/applications) eine eigene Anwendung und einen Bot erstellen. Den Token niemals in Discord, GitHub oder einem Chat veröffentlichen.
2. Unter Installation/Guild Install die Scopes `bot` und `applications.commands` auswählen; für das Core-Menü werden keine Administratorrechte und keine privilegierten Gateway-Intents benötigt. Installation auf dem eigenen Server bestätigen.
3. Entwicklermodus in Discord einschalten, Server-ID kopieren.
4. Eine der unten beschriebenen Einrichtungsarten verwenden. Der Assistent prüft Token und Serverzugriff; bei noch nicht installiertem Bot zeigt er den Einladungslink an.

### Weg A: lokale Datei oder Terminal

```bash
westmarch init
westmarch setup
westmarch run
```

`init` erstellt `westmarch-data/bootstrap.toml`, wenn noch keine Konfiguration vorhanden ist. Wahlweise `language = "de"`, `guild_id` und `bot_token` dort eintragen; freie Felder werden beim Setup in der Konsole abgefragt (Token verdeckt). Besser den Token verdeckt eintippen, statt ihn im Klartext zu speichern. Die Datei enthält ausschließlich die drei in [bootstrap.example.toml](../../config/bootstrap.example.toml) gezeigten Felder.

Die Tresor-Passphrase muss mindestens sechs Zeichen haben; eine längere schützt den Token besser, falls jemand die Tresor-Datei kopiert. Sie verschlüsselt den Token mit Argon2id und XChaCha20-Poly1305. Erst nach geprüfter Verschlüsselung, Speicherung und Wiederabruf wird der Klartextwert in der Bootstrap-Datei geleert. Alte Backups und gelöschte Klartextkopien können weiterhin Geheimnisse enthalten. Für unbeaufsichtigten Dienstbetrieb kann der Betreiber die Passphrase über `WESTMARCH_VAULT_PASSWORD` in einem geschützten Dienstkontext bereitstellen; nicht in Git, Befehlsargumenten oder öffentlich lesbaren Dateien speichern. Ohne Passphrase ist der Token aus dem Tresor nicht abrufbar; die Neueinrichtung/Tokenrotation ist noch kein eigener Assistent.

### Weg B: temporäre lokale HTML5-Einrichtung

```bash
westmarch setup-web
```

Ein Aufruf ohne Unterbefehl startet bei fehlender Laufzeitkonfiguration ebenfalls die Einrichtungswebseite (Standard-Port 8088, einstellbar mit `--port`). Ist der gewünschte Port belegt oder nicht erlaubt (z. B. 80 oder 443 ohne besondere Rechte), nimmt der Bot automatisch den ersten freien einfachen Ausweichport: 4040, 5050, 6060, 7070, 8080 oder 9090. Die angezeigte Adresse und den zufälligen einmaligen Einrichtungscode von der **lokalen** Konsole verwenden. Standardmäßig wird ausschließlich die Loopback-Adresse verwendet (`http://127.0.0.1:8088`), von einem anderen Computer aus über einen SSH-Tunnel erreichbar oder direkt mit `--lan`; siehe [Raspberry Pi ohne Bildschirm](#raspberry-pi-ohne-bildschirm). Der Listener ist zeitlich begrenzt, bricht nach erfolgreichem Setup ab und kann mit Strg+C beendet werden. Er ist nicht das öffentliche Webportal.

#### Zugriff aus dem Heimnetz

```bash
westmarch setup-web --lan
```

Der Bot erkennt die private IPv4-Adresse des Computers selbst. Gibt es mehrere, z. B. durch VPN oder Docker, fragt er nach; ohne Eingabemöglichkeit nennt er sie, und `--bind` wählt eine aus. Für diese Adresse erzeugt er ein Zertifikat, das nur für diese Einrichtung gilt. Der geheime Schlüssel bleibt im Arbeitsspeicher, wird nie gespeichert und ist nach dem Ende weg.

Weil niemand sonst dieses Zertifikat kennt, warnt der Browser. Vor dem Fortfahren in den Zertifikatsdetails des Browsers den **SHA-256-Fingerabdruck** mit dem Wert in der Konsole vergleichen; Groß- und Kleinschreibung und Doppelpunkte sind egal. Stimmt er nicht überein, die Seite schließen und nichts eingeben.

Wer versehentlich `http://` öffnet, wird auf demselben Port zu `https://` weitergeleitet. Unverschlüsselt nimmt der Bot keine Eingaben an.

#### Eigenes Zertifikat

Statt `--lan` lässt sich ein eigenes HTTPS-Zertifikat mit passendem IP-SAN verwenden:

```bash
westmarch setup-web --tls-cert /geschuetzt/cert.pem --tls-key /geschuetzt/key.pem
```

Bei genau einer erkannten privaten IPv4-Schnittstelle wird diese ausgewählt; andernfalls bleibt der sichere Loopback-Standard. Mit `--bind` kann eine tatsächlich vorhandene private IP ausdrücklich gewählt werden, mit `--port` der Port. Bei den Standardports 80 (HTTP) und 443 (HTTPS) funktioniert die Adresse auch ohne Portangabe. Der Server lauscht nie automatisch auf allen Schnittstellen; direkte LAN-Bindung ohne TLS oder eine öffentliche Adresse werden abgelehnt. Mit eigenem Zertifikat keinen Warnhinweis des Browsers ignorieren. Alternativ die CLI oder den geschützten SSH-Tunnel verwenden. Für den Standardaufruf ohne Unterbefehl können die TLS-Dateien über `WESTMARCH_SETUP_TLS_CERT` und `WESTMARCH_SETUP_TLS_KEY` bereitgestellt werden, der Port über `WESTMARCH_SETUP_PORT`. Nach der Einrichtung gibt es die [Webseite für Administratoren](gemeinschaft.md#webseite-für-administratoren).

## Raspberry Pi ohne Bildschirm

Benötigt werden ein 64-Bit-Raspberry-Pi-OS, das Paket `linux-aarch64` und SSH-Zugang vom PC. `pi` und `raspberrypi` stehen für den eigenen Benutzer- und Gerätenamen.

1. Per SSH anmelden, das Paket in einen eigenen Ordner entpacken und die Einrichtung starten:

   ```bash
   ssh pi@raspberrypi
   mkdir -p ~/westmarch && cd ~/westmarch
   unzip ~/westmarch-*-linux-aarch64.zip
   chmod +x westmarch
   ./westmarch setup-web --lan
   ```

2. Die angezeigte `https://`-Adresse am PC öffnen, den SHA-256-Fingerabdruck wie [oben beschrieben](#zugriff-aus-dem-heimnetz) vergleichen und das Formular mit dem Einrichtungscode aus der Konsole ausfüllen. Dafür sind 15 Minuten Zeit; danach den Befehl einfach neu starten.
3. Den Bot mit `./westmarch run` testen und mit Strg+C beenden.

Es geht auch ohne `--lan`:

- **Nur im Terminal:** `./westmarch setup` fragt alles direkt in der SSH-Sitzung ab.
- **SSH-Tunnel:** Auf dem Pi `./westmarch setup-web` starten, am PC in einem zweiten Terminal `ssh -L 8088:127.0.0.1:8088 pi@raspberrypi` ausführen und `http://127.0.0.1:8088` öffnen. Zeigt der Bot einen anderen Port an, muss er an beiden Stellen des Tunnels stehen.

### Automatisch starten

Das Paket enthält die Beispieldatei [westmarch.service](../../config/westmarch.service) für systemd. Darin Benutzer und Pfade anpassen. Die Tresor-Passphrase kommt in eine Datei, die nur root lesen kann:

```bash
sudo install -m 600 /dev/null /etc/westmarch.env
sudo nano /etc/westmarch.env
```

Inhalt ist eine einzige Zeile mit der eigenen Passphrase. Die einfachen Anführungszeichen sorgen dafür, dass Sonderzeichen unverändert bleiben; die Passphrase selbst darf keines enthalten:

```text
WESTMARCH_VAULT_PASSWORD='meine Passphrase'
```

Danach den Dienst einrichten:

```bash
sudo cp westmarch.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now westmarch
systemctl status westmarch
```

Meldungen zeigt `journalctl -u westmarch`. Vor einem Update oder `westmarch data export` den Bot mit `sudo systemctl stop westmarch` beenden.

## Aktualisieren

Versionen nach 0.1.0-alpha.3 installieren neuere auf Befehl selbst; von 0.1.0-alpha.3 aus das Programm einmal von Hand ersetzen. Den Bot beenden, dann im Ordner des Programms:

```bash
./westmarch update --check    # zeigt nur, ob es eine neue Version gibt
./westmarch update            # sichert die Daten, fragt nach und installiert
./westmarch update --undo     # zurück zur Version davor
```

Der Bot lädt das Paket für dein Gerät von GitHub, vergleicht die Prüfsumme und startet die neue Version einmal zur Probe. Klappt etwas nicht, bleibt alles, wie es war. Das alte Programm bleibt als `westmarch-previous` liegen. Eine ältere Version kann Daten einer neueren manchmal nicht lesen; dann hilft die [Sicherung](gemeinschaft.md#sichern-und-umziehen), die vor dem Update entstanden ist.

Wer Bescheid bekommen möchte, schaltet unter **Einstellungen** „Hinweis auf neue Versionen“ ein. Der Bot fragt dann einmal am Tag bei GitHub nach und meldet sich im Hauptmenü der Administratoren und im Kanal für Moderatoren. Von allein installiert er nichts.

## Discord

Nach erfolgreichem `westmarch run` registriert der Bot seine beiden Guild-Slash-Commands nur auf dem konfigurierten Server. Verwende eine **eigene** Discord-Anwendung; die Registrierung ersetzt vorhandene Guild-Commands dieser Anwendung in dieser Guild.

- `/westmarch`: privates Hauptmenü mit Originalprojekt-Link, den eingeschalteten Funktionen und Button für aktive Module; aus deren Liste lässt sich ein Modul per Auswahlmenü öffnen.
- `/wm-module action:list`: Modulliste (Administrator sieht auch deaktivierte Pakete).
- `/wm-module action:open id:...`: öffnet ein **aktiviertes** Modul.
- `/wm-module action:enable id:...` bzw. `disable`: nur Discord-Administratoren. Abhängigkeiten prüfen, Entscheidung dauerhaft speichern. Module mit eigenem Code zeigen vorher, was sie dürfen; dieselbe Verwaltung öffnet „Module verwalten“ im Hauptmenü.

Beim Feld `id` schlägt Discord passende Module vor; die ID muss nicht auswendig bekannt sein.

Live-Discord-Test benötigt eine vom Betreiber bereitgestellte eigene Test-Anwendung; die Offline-Tests verwenden keine echten Tokens.

## Separat herunterladbare Module

Die Erstinstallation enthält keine aktivierten oder installierten Module. Das optionale [Welcome-Paket](../../modules/packages/welcome.toml) demonstriert das eigenständige Datenpaketformat. Prüfe den SHA-256-Wert anhand der [Prüfsummendatei](../../modules/packages/welcome.toml.sha256). Lade Paket und Prüfsumme über einen vertrauenswürdigen Weg (eine Prüfsumme allein belegt keine Herausgeberidentität).

```bash
westmarch module install welcome.toml --sha256 <GEPRUEFTER_SHA256>
westmarch module list
westmarch module enable welcome
westmarch module disable welcome
```

Die lokale CLI unterstützt alternativ `westmarch module download <HTTPS-URL> --sha256 <GEPRUEFTER_SHA256>`. Erlaubt sind ausschließlich GitHub-Adressen über HTTPS, auch bei Weiterleitungen (höchstens fünf); damit funktionieren auch Dateien aus GitHub Releases. Pakete aus anderen Quellen als lokale Datei installieren. Entscheidend bleibt der geprüfte SHA-256-Wert. Das Paket ist maximal 8 MiB groß. Der Download ist eine ausdrückliche lokale Aktion, kein Discord-Befehl. Installation allein aktiviert nichts. Ein vom Betreiber bewusst gesetztes lokales CA-Zertifikatsbündel in `SSL_CERT_FILE` wird beim Modul-Download berücksichtigt; die HTTPS-Prüfung bleibt aktiv.

Es gibt zwei Arten: Panels zeigen feste Texte (TOML, `core_api = 1`). Module mit eigenem Code (`.wasm`, `core_api = 2`) laufen abgeschottet und dürfen nur, was ein Administrator beim Einschalten sieht; [so baut man sie](module.md). Keine stillen Updates, kein automatisches Nachladen. Der lokale Zustand bleibt nach Deaktivierung erhalten.

Seit 0.1.0-alpha.2 stehen zusätzlich kontrollierte Aktualisierung und Entfernung deklarativer Pakete zur Verfügung:

```bash
westmarch module disable welcome
westmarch module update welcome welcome-neu.toml --sha256 <GEPRUEFTER_SHA256>
westmarch module list
westmarch module enable welcome
```

Alternativ: `westmarch module update-download welcome <HTTPS-URL> --sha256 <GEPRUEFTER_SHA256>`. Die gleichen Download-Grenzen und TLS-Regeln wie bei der Installation gelten. Das Beispiel setzt eine separat bereitgestellte neuere Datei voraus; es wird kein neues Welcome-Paket mitgeliefert.

- Ein Update akzeptiert ausschließlich die gewählte Modul-ID, eine kompatible API und eine nach SemVer strikt höhere Version (andere Build-Metadaten allein genügen nicht). Eine aktive Version muss zuerst deaktiviert werden, ebenso ihre aktiven abhängigen Module. Neue Abhängigkeiten müssen vor erneuter Aktivierung ausdrücklich installiert und aktiviert sein. Zyklen, die durch das neue Paket entstehen, werden bereits bei Installation/Aktualisierung abgelehnt.
- Erfolgreiche Updates bleiben deaktiviert. Downgrade, automatisches Update und automatische Aktivierung sind nicht erlaubt; bei Validierungsfehlern bleibt der vorhandene Registereintrag unverändert.
- `westmarch module disable welcome` und anschließend `westmarch module remove welcome` entfernen ausschließlich den deaktivierten Registereintrag; installierte abhängige Pakete (auch deaktivierte) müssen zuerst entfernt oder passend aktualisiert werden. Der Befehl löscht keine Konfiguration, externen Paketdateien oder sonstigen Daten. Vor Wartungsarbeiten den Bot stoppen und das Datenverzeichnis geschützt sichern.
- Alle Paketoperationen (Installation, Update, Entfernung) sind absichtlich lokale Betreiberbefehle; Discord-Administratoren können bereits installierte Pakete wie bisher auflisten/öffnen/aktivieren/deaktivieren.

## Diagnose und Grenzen

```bash
westmarch doctor
westmarch doctor --online
cargo test --locked --workspace
```

`doctor` ändert nichts und kontaktiert Discord nur mit `--online`. Der Rückgabewert ist 0 bei einer vollständigen oder noch nicht eingerichteten Instanz und ungleich 0 bei einer unterbrochenen Einrichtung, beschädigten Dateien oder einem falschen Datenverzeichnis.

- **Unterbrochen:** `westmarch setup` (oder `setup-web`) erneut mit denselben Daten ausführen. Gültige Dateien bleiben erhalten, nur fehlende Schritte werden nachgeholt.
- **Beschädigt:** Die von `doctor` markierte Datei aus einer Sicherung wiederherstellen oder an einen sicheren Ort verschieben und die Einrichtung erneut starten.
- **Inkompatible Module:** Sie gelten als deaktiviert und sperren andere Module nicht. Mit `module update` aktualisieren oder mit `module remove` entfernen.

Der Modulstatus liegt in einem atomar geschriebenen und gesperrten JSON-Register, alle Daten zu Charakteren, Quests und Regeln in einer lokalen Datenbank; siehe [Charaktere, Quests und Regeln](gemeinschaft.md). Auf Wunsch liegen sie auf einem [PostgreSQL-Server](gemeinschaft.md#daten-auf-einem-postgresql-server). Die [KI](gemeinschaft.md#ki) ist ausgeschaltet, bis ein Anbieter eingerichtet ist. Der Bot legt keine Kanäle oder Rollen an. Verwende einen eigenen Testserver und keine Produktionsdaten. Vorhandene Dateien nicht unbedacht löschen.
