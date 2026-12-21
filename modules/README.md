# Optional modules / Optionale Module

The Core is independent of every optional module. Download and install each package separately; installation always leaves it disabled. / Der Core funktioniert unabhängig von allen optionalen Modulen. Pakete einzeln herunterladen und installieren; sie bleiben zunächst deaktiviert.

| Package / Paket | Description / Beschreibung | Checksum / Prüfsumme |
|---|---|---|
| [welcome.toml](packages/welcome.toml) | Declarative welcome panel / Deklaratives Begrüßungspanel | [SHA-256](packages/welcome.toml.sha256) |

```bash
westmarch module download https://raw.githubusercontent.com/Shining-Moon-54/DnD-Westmarch-Like-Bot/main/modules/packages/welcome.toml --sha256 243fb7b993d66748458df2f3efc93a48dcad19c607754b09bf10c266f8286f90
westmarch module list
westmarch module enable welcome
```

The example package is not bundled or enabled by the core binary. API 1 accepts declarative panel data only; no executable code is downloaded or run. / API 1 akzeptiert ausschließlich deklarative Panel-Daten. Spätere funktionale Module benötigen die geplante isolierte Plugin-Schnittstelle.

## Updates and removal / Aktualisierung und Entfernung

Source builds after Alpha_01 only (no new official release yet). / Nur Quellcode-Builds nach Alpha_01 (noch kein neuer offizieller Release).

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
