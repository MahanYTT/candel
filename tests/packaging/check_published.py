"""Opt-in: inspect (never execute/install) known PUBLIC v6.1.0 artifacts in a temporary directory.
Six historical downloads, about 30 MB. This proves neither signing nor the current candidate.
"""
import argparse
import hashlib
from pathlib import Path
import plistlib
import re
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from release_check import names, verify
TAG = "v6.1.0"
BASE = "https://github.com/MahanYTT/candel/releases/download/" + TAG
MANIFEST = "ff5ceb728210916b6743bab8c07f9b85479c4eb0d15791d8b4ef2aed5a8a3013"


def download(name, dest):
    subprocess.run(["curl", "--fail", "--location", "--proto", "=https", "--proto-redir", "=https",
                    "--silent", "--show-error", "--retry", "1", "--max-time", "90", "--max-filesize", str(50 << 20),
                    "--output", str(dest), f"{BASE}/{name}"], check=True, timeout=100)


def min_os(exe):
    """Inspect one little-endian 64-bit ARM Mach-O deployment target."""
    if len(exe) < 32 or struct.unpack_from("<II", exe) != (0xfeedfacf, 0x0100000c):
        raise ValueError("unrecognized Mach-O architecture")
    count = struct.unpack_from("<I", exe, 16)[0]
    offset = 32
    for _ in range(count):
        kind, size = struct.unpack_from("<II", exe, offset)
        if size < 8 or offset + size > len(exe):
            raise ValueError("malformed Mach-O command")
        if kind == 0x32:
            v = struct.unpack_from("<I", exe, offset + 12)[0]
            return f"{v >> 16}.{(v >> 8) & 255}.{v & 255}"
        offset += size
    raise ValueError("no release deployment target")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--public-download", action="store_true", required=True, help="fetch the known upstream release")
    parser.add_argument("--seven-zip", help="optional installed 7-Zip, for reading actual Mach-O deployment targets")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="candel-release-format-") as tmp:
        tmp = Path(tmp)
        upstream = tmp / "upstream.txt"
        download("SHA256SUMS.txt", upstream)
        if hashlib.sha256(upstream.read_bytes()).hexdigest() != MANIFEST:
            raise SystemExit("legacy manifest differs from the checked release")
        expected = {}
        for line in upstream.read_text(encoding="utf-8").splitlines():
            match = re.fullmatch(r"([0-9a-f]{64})\s+\*?(?:\./)?([-\w.]+)", line)
            if not match or match[2] in expected:
                raise ValueError("invalid upstream manifest")
            expected[match[2]] = match[1]
        if sorted(expected) != names(TAG):
            raise SystemExit("upstream release has a different matrix")
        files = tmp / "artifacts"
        files.mkdir()
        for name in sorted(expected):
            p = files / name
            download(name, p)
            value = hashlib.sha256(p.read_bytes()).hexdigest()
            if value != expected[name]:
                raise SystemExit(f"{name}: published hash mismatch")
            print(name, p.stat().st_size, value)
        verify(files, TAG)
        winget = (ROOT / "packaging/winget/MahanYTT.Candel.yaml").read_text().lower()
        cask = (ROOT / "packaging/homebrew/candel.rb").read_text().lower()
        if expected["Candel-Setup-windows-x86_64.exe"] not in winget or expected["Candel-macos-aarch64.dmg"] not in cask:
            raise ValueError("local package manifest does not match the published artifact bytes")
        if args.seven_zip:
            path = str(files / "Candel-macos-aarch64.dmg")
            info = plistlib.loads(subprocess.check_output([args.seven_zip, "x", "-so", path, "Candel.app/Contents/Info.plist"]))
            print("Published bundle minimum macOS:", info.get("LSMinimumSystemVersion", "not supplied"))
            for name in ("candel-desktop", "candel"):
                b = subprocess.check_output([args.seven_zip, "x", "-so", str(files / "Candel-macos-aarch64.dmg"),
                                              "Candel.app/Contents/MacOS/" + name])
                print("Published arm64 Mach-O", name, "minimum deployment target", min_os(b))
        print("Verified 6 historical assets and local manifest pins; no binary was run.")


if __name__ == "__main__":
    main()
