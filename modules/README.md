# Optional modules / Optionale Module

The Core is independent of every optional module. Download and install each package separately; installation always leaves it disabled. / Der Core funktioniert unabhängig von allen optionalen Modulen. Pakete einzeln herunterladen und installieren; sie bleiben zunächst deaktiviert.

| Package / Paket | Description / Beschreibung | Checksum / Prüfsumme |
|---|---|---|
| [welcome.toml](packages/welcome.toml) | Declarative welcome panel / Deklaratives Begrüßungspanel | [SHA-256](packages/welcome.toml.sha256) |
| [notice-board.wasm](packages/notice-board.wasm) | Example with own code: players pin up notes / Beispiel mit eigenem Code: Schwarzes Brett für Spieler ([source / Quelltext](examples/notice-board/src/lib.rs)) | [SHA-256](packages/notice-board.wasm.sha256) |
| [raffle.wasm](packages/raffle.wasm) | Example with own code: raffle with tickets for a currency of the server / Beispiel mit eigenem Code: Tombola mit Losen gegen eine Währung des Servers ([source / Quelltext](examples/raffle/src/lib.rs)) | [SHA-256](packages/raffle.wasm.sha256) |

**Build your own / Selbst bauen:** [English](../docs/en/modules.md) · [Deutsch](../docs/de/module.md)

```bash
westmarch module download https://raw.githubusercontent.com/Shining-Moon-54/DnD-Westmarch-Like-Bot/main/modules/packages/welcome.toml --sha256 243fb7b993d66748458df2f3efc93a48dcad19c607754b09bf10c266f8286f90
westmarch module list
westmarch module enable welcome
```

No package is bundled or enabled by the core binary. Panels (`.toml`) contain texts only. Programs (`.wasm`) contain code, which runs in isolation and may only do what an administrator has seen and allowed. / Kein Paket ist im Programm enthalten oder eingeschaltet. Panels (`.toml`) enthalten nur Texte. Programme (`.wasm`) enthalten Code; er läuft abgeschottet und darf nur, was ein Administrator gesehen und erlaubt hat.

## Updates and removal / Aktualisierung und Entfernung

Since 0.1.0-alpha.2. / Seit 0.1.0-alpha.2.

```bash
westmarch module disable welcome
westmarch module update welcome welcome-new.toml --sha256 <VERIFIED_SHA256>
# Or: westmarch module update-download welcome <HTTPS-URL> --sha256 <VERIFIED_SHA256>
westmarch module enable welcome
# To remove instead:
westmarch module disable welcome
westmarch module remove welcome
```

Supply a separately distributed, trusted newer package and checksum. The update must have the same ID, compatible API and a strictly newer SemVer version. It stays disabled until explicitly enabled. Removal is blocked by any installed dependant. / Ein separat bereitgestelltes, vertrauenswürdiges neueres Paket mit Prüfsumme verwenden. Das Update benötigt dieselbe ID, eine kompatible API und eine strikt höhere SemVer-Version. Es bleibt bis zur ausdrücklichen Aktivierung deaktiviert. Entfernen ist gesperrt, solange installierte Module davon abhängen.

[Alpha DE](../docs/de/alpha.md) · [Alpha EN](../docs/en/alpha.md)
