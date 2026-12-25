"""Check all built packages and collect them for a release.

Usage: python scripts/verify_release.py ARTIFACTS_DIR OUTPUT_DIR
"""
import hashlib
import pathlib
import shutil
import sys
import zipfile

from package import BUNDLED, read_version

PLATFORMS = ("linux-x86_64", "linux-aarch64", "windows-x86_64", "windows-aarch64")


def verify_checksum(payload: pathlib.Path) -> str:
    """Compare a file with its .sha256 file and return the digest."""
    checksum = payload.with_name(payload.name + ".sha256")
    expected, name = checksum.read_text(encoding="utf-8").split()
    if pathlib.PurePosixPath(name).name != payload.name:
        raise SystemExit(f"Wrong checksum filename: {checksum}")
    digest = hashlib.sha256(payload.read_bytes()).hexdigest()
    if digest != expected.lower():
        raise SystemExit(f"SHA-256 mismatch: {payload}")
    return digest


def verify_archive(archive: pathlib.Path, platform: str) -> None:
    """The ZIP must be intact and contain exactly the expected files."""
    binary = "westmarch.exe" if platform.startswith("windows") else "westmarch"
    with zipfile.ZipFile(archive) as z:
        if set(z.namelist()) != {binary, *BUNDLED.values()} or z.testzip() is not None:
            raise SystemExit(f"Invalid release archive: {archive}")


def main(artifacts: pathlib.Path, output: pathlib.Path) -> None:
    payloads = []
    for platform in PLATFORMS:
        archive = artifacts / f"westmarch-{platform}" / f"westmarch-{read_version()}-{platform}.zip"
        verify_archive(archive, platform)
        payloads.append(archive)
    payloads.append(artifacts / "optional-modules" / "welcome.toml")

    output.mkdir()
    for payload in payloads:
        digest = verify_checksum(payload)
        shutil.copyfile(payload, output / payload.name)
        checksum = output / f"{payload.name}.sha256"
        checksum.write_bytes(f"{digest}  {payload.name}\n".encode())
        print(f"Verified {payload.name}: {digest}")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    main(pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]))
