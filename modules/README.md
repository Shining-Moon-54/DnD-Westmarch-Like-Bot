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

[Alpha DE](../docs/de/alpha.md) · [Alpha EN](../docs/en/alpha.md)
