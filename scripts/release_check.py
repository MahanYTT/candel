"""Verify the tag/artifact contract; never builds, signs, publishes or installs anything."""
import argparse
from hashlib import sha256
from pathlib import Path
import re
import subprocess
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
TAG = re.compile(r"v(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\Z", re.ASCII)


def validate_tag(tag, *, checkout=False):
    if not TAG.fullmatch(tag):
        raise ValueError("select an exact stable release tag, vMAJOR.MINOR.PATCH")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    if version != tag[1:]:
        raise ValueError(f"tag {tag} does not match checked-out workspace version {version}")
    if checkout:
        def rev(ref):
            return subprocess.check_output(["git", "rev-parse", "--verify", ref], cwd=ROOT, text=True).strip()
        if rev("HEAD") != rev("refs/tags/" + tag + "^{commit}"):
            raise ValueError("checkout does not correspond to this tag")
    return tag


def names(tag):
    return sorted(["Candel-Setup-windows-x86_64.exe", "Candel-macos-aarch64.dmg",
                   "Candel-linux-amd64.deb", "Candel-linux-x86_64.AppImage",
                   *(f"candel-daemon-{tag}-linux-{arch}.tar.gz" for arch in ("aarch64", "x86_64"))])


def stream_hash(file):
    digest = sha256()
    for chunk in iter(lambda: file.read(1 << 20), b""):
        digest.update(chunk)
    return digest.hexdigest()


def validate_tar(path, machine):
    roles = {}
    seen = set()
    with tarfile.open(path, "r:gz") as archive:
        for member in archive:
            name = member.name.removeprefix("./")
            if name in {"", "."} and member.isdir():
                continue
            if (name not in {"candel", "candel-daemon", "LICENSE", "NOTICE", "README.md"}
                    or name in seen or not member.isfile() or not (0 < member.size <= 256 << 20)):
                raise ValueError(f"unexpected, empty, duplicated or non-regular archive member: {name}")
            seen.add(name)
            if name in {"candel", "candel-daemon"}:
                if not member.mode & 0o111:
                    raise ValueError(f"{name} is not executable")
                with archive.extractfile(member) as f:
                    header = f.read(64)
                    if (len(header) != 64 or header[:6] != b"\x7fELF\x02\x01"
                            or int.from_bytes(header[18:20], "little") != machine):
                        raise ValueError(f"{name} is not a 64-bit executable for the named architecture")
                    f.seek(0)
                    roles[name] = stream_hash(f)
    if seen != {"candel", "candel-daemon", "LICENSE", "NOTICE", "README.md"}:
        raise ValueError("headless package is incomplete")
    if len(set(roles.values())) != 2:
        raise ValueError("CLI and daemon must be two distinct executable files")


def verify(directory, tag):
    expected = names(tag)
    actual = sorted(p.name for p in directory.iterdir())
    if actual != expected:
        raise ValueError(f"artifacts differ from matrix: missing={set(expected)-set(actual)}, extra={set(actual)-set(expected)}")
    output = []
    for name in expected:
        p = directory / name
        if not p.is_file() or p.is_symlink() or p.stat().st_size <= 64:
            raise ValueError(f"invalid release asset: {name}")
        with p.open("rb") as f:
            head = f.read(16)
            if name.endswith(".exe") and head[:2] != b"MZ":
                raise ValueError("invalid Windows installer format")
            if name.endswith(".deb") and head[:8] != b"!<arch>\n":
                raise ValueError("invalid Debian archive format")
            if name.endswith(".AppImage") and (head[:4] != b"\x7fELF" or head[8:11] != b"AI\x02"):
                raise ValueError("invalid type-2 AppImage format")
            if name.endswith(".dmg"):
                f.seek(-512, 2)
                if f.read(4) != b"koly":
                    raise ValueError("invalid macOS disk image format")
            f.seek(0)
            output.append(f"{stream_hash(f)}  {name}\n")
        if name.endswith(".tar.gz"):
            validate_tar(p, 183 if name.endswith("-aarch64.tar.gz") else 62)
    manifest = directory / "SHA256SUMS.txt"
    with manifest.open("x", encoding="ascii", newline="\n") as f:
        f.writelines(output)
    return manifest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--checkout", action="store_true")
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    validate_tag(args.tag, checkout=args.checkout)
    if args.artifacts:
        manifest = verify(args.artifacts, args.tag)
        print(manifest.read_text(), end="")


if __name__ == "__main__":
    main()
