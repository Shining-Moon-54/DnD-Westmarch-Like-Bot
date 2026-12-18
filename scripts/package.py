"""Package an already-built executable; never builds or signs on its own."""
import argparse
import hashlib
import pathlib
import zipfile

parser = argparse.ArgumentParser()
parser.add_argument("--platform", required=True)
parser.add_argument("--version", required=True)
parser.add_argument("--bin", required=True, type=pathlib.Path)
args = parser.parse_args()
if not args.bin.is_file():
    raise SystemExit("Executable missing")
dest = pathlib.Path("dist")
dest.mkdir(exist_ok=True)
archive = dest / f"westmarch-{args.version}-{args.platform}.zip"
with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
    z.write(args.bin, args.bin.name)
    z.write("LICENSE", "LICENSE")
    z.write("docs/de/alpha.md", "INSTALL-DE.md")
    z.write("docs/en/alpha.md", "INSTALL-EN.md")
    z.write("config/bootstrap.example.toml", "bootstrap.example.toml")
digest = hashlib.sha256(archive.read_bytes()).hexdigest()
archive.with_suffix(archive.suffix + ".sha256").write_text(f"{digest}  {archive.name}\n", encoding="utf-8")
print(archive, digest)
