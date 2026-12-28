"""Black-box installer contract. Uses a temporary fake release and no network/real install."""
import hashlib
import io
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
INSTALLER = ROOT / "deploy/install.sh"
ASSET = "candel-daemon-v6.1.0-linux-x86_64.tar.gz"
IMAGE = "Candel-linux-x86_64.AppImage"


@unittest.skipUnless(os.name == "posix", "run on POSIX (including WSL)")
class Installer(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.top = Path(tmp.name)
        self.shop, self.bin = self.top / "release", self.top / "install dir"
        self.shop.mkdir()
        self.tools = self.top / "tools"
        self.tools.mkdir()
        self.script("uname", 'case "$1" in -s) echo "${TEST_OS:-Linux}";; -m) echo "${TEST_ARCH:-x86_64}";; *) exit 2;; esac')
        self.script("curl", """
out=''
while [ "$#" -gt 0 ]; do
  case "$1" in -o) shift;out=$1;; https://*) url=$1;; esac
  shift
done
printf '%s\\n' "$url" >> "$TEST_CALLS"
case "$url" in https://github.com/MahanYTT/candel/releases/download/v6.1.0/*) :;; *) exit 2;; esac
/bin/cp "$TEST_RELEASE/${url##*/}" "$out"
""")
        self.env = dict(PATH=str(self.tools) + ":" + os.defpath, HOME=str(self.top), TMPDIR=str(self.top),
                        TEST_RELEASE=str(self.shop), TEST_CALLS=str(self.top / "calls"),
                        CANDEL_INSTALL_DIR=str(self.bin), CANDEL_COMPONENT="daemon", LC_ALL="C")
        self.package()

    def script(self, name, contents):
        path = self.tools / name
        path.write_text("#!/bin/sh\nset -eu\n" + contents.strip() + "\n")
        path.chmod(0o755)

    def package(self, members=None):
        members = members if members is not None else [("./candel-daemon", b"daemon fixture"), ("./candel", b"cli fixture")]
        with tarfile.open(self.shop / ASSET, "w:gz") as archive:
            for name, body in members:
                info = tarfile.TarInfo(name)
                info.size = len(body)
                archive.addfile(info, io.BytesIO(body))
        (self.shop / IMAGE).write_bytes(b"desktop fixture")
        lines = []
        for f in (ASSET, IMAGE):
            lines.append(hashlib.sha256((self.shop / f).read_bytes()).hexdigest() + "  " + f)
        (self.shop / "SHA256SUMS.txt").write_text("\n".join(lines) + "\n")

    def invoke(self, *args, succeeds, **env):
        res = subprocess.run(["sh", str(INSTALLER), *args], env=dict(self.env, **env),
                             capture_output=True, text=True, timeout=10)
        self.assertEqual(res.returncode == 0, succeeds, res.stdout + res.stderr)
        return res.stdout + res.stderr

    def test_exact_published_shape(self):
        self.invoke(succeeds=True)
        self.assertEqual((self.bin / "candel").read_bytes(), b"cli fixture")
        self.assertEqual((self.bin / "candel-daemon").read_bytes(), b"daemon fixture")
        self.assertFalse((self.bin / "candel-desktop").exists())

    def test_gui_combined_is_atomic_and_uses_actual_three_artifacts(self):
        self.bin.mkdir()
        (self.bin / "candel").write_bytes(b"existing-cli")
        (self.shop / IMAGE).write_bytes(b"wrong desktop")
        self.invoke(succeeds=False, CANDEL_COMPONENT="all")
        self.assertEqual((self.bin / "candel").read_bytes(), b"existing-cli")
        self.assertEqual(list(self.bin.iterdir()), [self.bin / "candel"])
        self.package()
        self.invoke(succeeds=True, CANDEL_COMPONENT="all")
        self.assertEqual({f.name for f in self.bin.iterdir()}, {"candel", "candel-daemon", "candel-desktop"})

    def test_preexisting_symlink_and_directories_never_overwritten(self):
        self.bin.mkdir()
        other = self.top / "unrelated-user-file"
        other.write_bytes(b"unrelated")
        (self.bin / "candel").symlink_to(other)
        self.invoke(succeeds=False)
        self.assertTrue((self.bin / "candel").is_symlink())
        self.assertEqual(other.read_bytes(), b"unrelated")
        self.assertFalse((self.bin / "candel-daemon").exists())
        (self.bin / "candel").unlink()
        (self.bin / "candel").mkdir()
        self.invoke(succeeds=False)
        self.assertTrue((self.bin / "candel").is_dir())
        self.assertFalse((self.bin / "candel-daemon").exists())

    def test_failed_install_restores_every_original(self):
        self.bin.mkdir()
        for name in ("candel", "candel-daemon"):
            (self.bin / name).write_bytes(("prior-" + name).encode())
        self.script("mv", '''
case "$1" in */.candel-install.*/candel) exit 6;; esac
exec /bin/mv "$@"
''')
        self.invoke(succeeds=False)
        self.assertEqual((self.bin / "candel").read_bytes(), b"prior-candel")
        self.assertEqual((self.bin / "candel-daemon").read_bytes(), b"prior-candel-daemon")
        self.assertEqual(len(list(self.bin.iterdir())), 2)

    def test_checksum_modes_and_rejection(self):
        m = self.shop / "SHA256SUMS.txt"
        orig = m.read_text()
        m.write_text(orig.replace("  ", " *"))
        self.invoke(succeeds=True)
        for manifest in (orig + orig, "x" * 64 + "  " + ASSET + "\n", orig.splitlines()[1], ""):
            with self.subTest(manifest=manifest[:8]):
                m.write_text(manifest)
                self.invoke(succeeds=False)
                self.assertEqual((self.bin / "candel").read_bytes(), b"cli fixture")

    def test_refuses_incomplete_empty_and_duplicate_archive(self):
        for members in ([("candel", b"real")], [("candel", b""), ("candel-daemon", b"daemon")],
                        [("candel", b"one"), ("./candel", b"two"), ("candel-daemon", b"daemon")]):
            with self.subTest(members=members):
                self.package(members)
                self.invoke(succeeds=False)
                self.assertFalse(self.bin.exists())

    def test_component_matrix_never_installs_a_different_product(self):
        for os_name, arch, comp, ok in [
            ("Linux", "aarch64", "desktop", False), ("Linux", "aarch64", "all", False),
            ("Linux", "arm64", "daemon", True), ("Darwin", "arm64", "desktop", True),
            ("Darwin", "x86_64", "desktop", False), ("Darwin", "arm64", "daemon", False),
            ("Darwin", "arm64", "all", False), ("FreeBSD", "amd64", "auto", False),
            ("Linux", "i386", "desktop", False), ("Linux", "amd64", "other", False),
        ]:
            with self.subTest(os=os_name, arch=arch, comp=comp):
                self.invoke("--dry-run", succeeds=ok, TEST_OS=os_name, TEST_ARCH=arch, CANDEL_COMPONENT=comp)
        self.assertFalse(self.bin.exists())
        self.assertFalse((self.top / "calls").exists())

    def test_dry_run_and_bad_inputs_make_no_changes(self):
        self.assertIn("No files written", self.invoke("--dry-run", succeeds=True))
        for setting in ({"CANDEL_VERSION": "main"}, {"CANDEL_VERSION": "../v6.1.0"}, {"CANDEL_REPO": "evil///path"},
                        {"CANDEL_INSTALL_DIR": "relative"}, {"CANDEL_INSTALL_DIR": "/"}):
            self.invoke(succeeds=False, **setting)
        self.invoke("--typo", succeeds=False)
        self.assertFalse((self.top / "calls").exists())
        self.assertFalse(self.bin.exists())


class Mirrors(unittest.TestCase):
    def test_site_serves_same_installer(self):
        self.assertEqual((ROOT / "apps/candel-site/install.sh").read_bytes(), INSTALLER.read_bytes())


if __name__ == "__main__":
    unittest.main()
