# Charaktere, Quests und Regeln benutzen

[Übersicht](README.md) · [English](../en/community.md)

Beschreibt, was der Bot auf dem Entwicklungsstand **heute** kann. Alles läuft über `/westmarch` in Discord, ohne Webseite. Getestet mit einem nachgebauten Discord, noch nicht mit einem echten Server.

## Einschalten (Administrator)

Alle Funktionen sind nach der Installation aus. `/westmarch` → **Einstellungen**:

1. **Funktionen** wählen: Charaktere und XP, Quests (braucht Charaktere), Regelwerk.
2. **Moderatorenrolle** (prüft Charaktere, pflegt Regeln) und **DM-Rolle** (schreibt Quests aus) festlegen. Administratoren dürfen immer beides.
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

## Charaktere und Aufstieg

- Anlegen über einen Link von D&D Beyond (Charakter dort auf „Public“), eine hochgeladene JSON-Datei oder von Hand. Moderatoren sehen alle importierten Einträge und geben frei, verlangen Änderungen oder lehnen ab.
- Der Bot fragt D&D Beyond nur auf ausdrücklichen Knopfdruck des Spielers ab. Die Schnittstelle ist nicht offiziell. Der Projektinhaber hat die Nutzung für dieses private Projekt freigegeben; **für ein kommerzielles Projekt muss sie vorher geklärt werden.**
- XP lösen nie einen Aufstieg oder eine Nachricht aus. Der Spieler wählt „Aufstieg prüfen“, beginnt ihn, ändert das Level selbst auf D&D Beyond und schließt ihn ab. Erst dann werden die XP genau einmal abgezogen; der Preis steht seit Beginn fest.
- Bei verknüpften Charakteren muss D&D Beyond das neue Level zeigen. Bei einer hochgeladenen Datei vertraut der Bot ihrem Inhalt.
- XP-Korrekturen durch Moderatoren brauchen eine Begründung und stehen im Verlauf.

## Quests

Entwurf → Veröffentlichen → Anmeldungen → Teilnehmer wählen → Beginnen → Abschließen.

- **Anmelden** zeigt nur passende Charaktere und nennt bei den anderen den Grund. Persönliche Grenzen sieht nur der DM (und Moderatoren); sie werden beim Ende der Quest gelöscht.
- Ändern sich Level, Grenzen oder Einstellungen, prüft der Bot offene Anmeldungen erneut und informiert Betroffene privat. Laufende Quests bleiben unverändert.
- **Anmeldeschluss:** Gibt es insgesamt zu wenige Anmeldungen, wird die Quest abgesagt. Sonst erinnert der Bot den DM an die Auswahl. **Beginn:** Sind zu wenige Spieler ausgewählt, wird sie abgesagt.
- **Abschließen:** Dauer und Anwesende bestätigen, dann bucht der Bot die XP genau einmal. DM-XP sammeln sich auf dem Konto; ob sie auf eigene Charaktere übertragbar sind, bestimmt der Administrator.
- Private Nachrichten blockiert? Dann wartet der Text im Hauptmenü.

## Regelwerk

Moderatoren schreiben Entwürfe und veröffentlichen sie ausdrücklich. Alte Versionen bleiben abrufbar. Spieler blättern und suchen im Menü. Ist ein Forum eingestellt, legt der Bot je Regel einen Beitrag an und aktualisiert ihn; gelöschte Beiträge entstehen bei der nächsten Änderung neu.

## Sichern und umziehen

Alle Daten liegen in `westmarch.redb` im Datenverzeichnis. Bot stoppen, dann:

```bash
westmarch data export sicherung.jsonl
westmarch data import sicherung.jsonl   # nur in eine Instanz ohne Daten
```

Der Export ist lesbarer Text (JSON Lines) mit Prüfsumme und enthält persönliche Angaben, also geschützt aufbewahren. Token und Module sind nicht enthalten.
