"""Print the CHANGELOG.md section of the current version as release notes."""
import re
import sys

from package import REPOSITORY, ROOT, read_version


def section(changelog: str, version: str) -> str:
    """Text below the heading `## <version> ...` up to the next one."""
    pattern = rf"^## {re.escape(version)}(?=\s|$).*?\n(.*?)(?=^## |\Z)"
    match = re.search(pattern, changelog, re.MULTILINE | re.DOTALL)
    if not match or not match.group(1).strip():
        raise SystemExit(f"CHANGELOG.md has no section '## {version}'")
    return match.group(1).strip()


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    text = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
    print("**KI-unterstützt erstellt / Created with AI assistance.**\n")
    print(section(text, read_version()))
    print(f"\n[Originalprojekt / Original project]({REPOSITORY})")
