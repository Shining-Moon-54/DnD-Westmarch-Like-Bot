"""Package an already-built executable; never builds or signs on its own.

Usage: python scripts/package.py --platform linux-x86_64 --bin target/release/westmarch
"""
import argparse
import hashlib
import os
import pathlib
import posixpath
import re
import subprocess
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
REPOSITORY = "https://github.com/Shining-Moon-54/DnD-Westmarch-Like-Bot"

# Repository path -> name inside the ZIP.
# NOTE: scripts/verify_release.py and the tests use this list, too.
BUNDLED = {
    "LICENSE": "LICENSE",
    "docs/de/alpha.md": "INSTALL-DE.md",
    "docs/en/alpha.md": "INSTALL-EN.md",
    "config/bootstrap.example.toml": "bootstrap.example.toml",
    "config/westmarch.service": "westmarch.service",
}
MARKDOWN_LINK = re.compile(r"\]\(([^)\s]+)\)")


def read_version() -> str:
    """The version in Cargo.toml is the only place where it is maintained."""
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    section = text.split("[workspace.package]", 1)[1].split("\n[", 1)[0]
    return re.search(r'^version\s*=\s*"([^"]+)"', section, re.MULTILINE).group(1)


def read_commit() -> str:
    """Commit for links to files that are not part of the ZIP."""
    return os.environ.get("GITHUB_SHA") or subprocess.run(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, check=True, capture_output=True, text=True
    ).stdout.strip()


def rewrite_links(markdown: str, source: str, commit: str) -> str:
    """Make relative links work after unpacking.

    Links to bundled files point to their name in the ZIP, all others to the
    matching version of the file on GitHub.
    """

    def replace(match: re.Match) -> str:
        target = match.group(1)
        if re.match(r"[a-z]+:|#", target):
            return match.group(0)
        file, hash_sign, anchor = target.partition("#")
        path = posixpath.normpath(posixpath.join(posixpath.dirname(source), file))
        link = BUNDLED.get(path) or f"{REPOSITORY}/blob/{commit}/{path}"
        return f"]({link}{hash_sign}{anchor})"

    return MARKDOWN_LINK.sub(replace, markdown)


def build_archive(binary: pathlib.Path, platform: str, dest: pathlib.Path) -> pathlib.Path:
    commit = read_commit()
    dest.mkdir(exist_ok=True)
    archive = dest / f"westmarch-{read_version()}-{platform}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        z.write(binary, binary.name)
        for source, name in BUNDLED.items():
            if source.endswith(".md"):
                text = (ROOT / source).read_text(encoding="utf-8")
                z.writestr(name, rewrite_links(text, source, commit))
            else:
                z.write(ROOT / source, name)
    return archive


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", required=True)
    parser.add_argument("--bin", required=True, type=pathlib.Path)
    args = parser.parse_args()
    if not args.bin.is_file():
        raise SystemExit("Executable missing")
    archive = build_archive(args.bin, args.platform, pathlib.Path("dist"))
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    checksum = archive.with_name(archive.name + ".sha256")
    checksum.write_bytes(f"{digest}  {archive.name}\n".encode())
    print(archive, digest)


if __name__ == "__main__":
    main()
