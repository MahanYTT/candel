"""Artifact format verification only. Fixture binaries are never executed."""
import hashlib
import io
from pathlib import Path
import struct
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from release_check import names, validate_tar, verify

TAG = "v7.2.1"


def elf(machine, payload):
    header = bytearray(64)
    header[:7] = b"\x7fELF\x02\x01\x01"
    struct.pack_into("<H", header, 18, machine)
    return bytes(header) + payload


def tar(path, machine, overrides=None, duplicate=False):
    data = {"candel": elf(machine, b"cli"), "candel-daemon": elf(machine, b"daemon"),
            "LICENSE": b"license", "NOTICE": b"notice", "README.md": b"readme"}
    if overrides:
        data.update(overrides)
    with tarfile.open(path, "w:gz") as t:
        for name, blob in list(data.items()) + ([("candel", data["candel"])] if duplicate else []):
            i = tarfile.TarInfo("./" + name)
            i.size, i.mode = len(blob), 0o755 if name.startswith("candel") else 0o644
            t.addfile(i, io.BytesIO(blob))


class Release(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for name in names(TAG):
            p = self.root / name
            if name.endswith(".tar.gz"):
                tar(p, 183 if name.endswith("aarch64.tar.gz") else 62)
            elif name.endswith(".dmg"):
                p.write_bytes(b"payload" + b"koly" + bytes(508))
            elif name.endswith(".AppImage"):
                p.write_bytes(b"\x7fELF" + bytes(4) + b"AI\x02" + bytes(200))
            elif name.endswith(".exe"):
                p.write_bytes(b"MZ" + bytes(200))
            elif name.endswith(".deb"):
                p.write_bytes(b"!<arch>\n" + bytes(200))

    def test_exact_matrix_checksums_and_no_clobber(self):
        m = verify(self.root, TAG)
        self.assertEqual(len(m.read_text().splitlines()), 6)
        for row in m.read_text().splitlines():
            h, name = row.split("  ")
            self.assertEqual(h, hashlib.sha256((self.root / name).read_bytes()).hexdigest())
        with self.assertRaises(ValueError):
            verify(self.root, TAG)
        self.assertTrue(m.is_file())

    def test_missing_extra_and_wrong_container(self):
        name = "Candel-linux-amd64.deb"
        p = self.root / name
        old = p.read_bytes()
        p.unlink()
        with self.assertRaisesRegex(ValueError, "missing"):
            verify(self.root, TAG)
        p.write_bytes(old)
        x = self.root / "private.env"
        x.write_bytes(b"not an asset")
        with self.assertRaisesRegex(ValueError, "extra"):
            verify(self.root, TAG)
        x.unlink()
        p.write_bytes(b"not deb" + bytes(100))
        with self.assertRaisesRegex(ValueError, "Debian"):
            verify(self.root, TAG)
        self.assertFalse((self.root / "SHA256SUMS.txt").exists())

    def test_distinct_elf_roles_arch_and_archive_members(self):
        p = self.root / f"candel-daemon-{TAG}-linux-x86_64.tar.gz"
        for machine, extras, dup, error in [
            (183, {}, False, "architecture"), (62, {"candel": elf(62, b"daemon")}, False, "distinct"),
            (62, {}, True, "duplicated"), (62, {"candel": b"no executable"}, False, "executable"),
            (62, {"extra-tool": b"extra"}, False, "unexpected")
        ]:
            with self.subTest(case=error):
                tar(p, machine, extras, dup)
                with self.assertRaisesRegex(ValueError, error):
                    validate_tar(p, 62)


if __name__ == "__main__":
    unittest.main()
