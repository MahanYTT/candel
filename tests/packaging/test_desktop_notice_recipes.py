"""Source-level recipe checks; these do not run Inno Setup, macOS DMG or Linux installers."""
import hashlib
from pathlib import Path
import re
import shlex
import unittest

ROOT=Path(__file__).resolve().parents[2]
FILES={
    "apps/candel-desktop/GPUI-LICENSE-APACHE",
    "packaging/notices/Inter-OFL.txt",
    "packaging/notices/JetBrainsMono-OFL.txt",
}


class DesktopNoticeRecipes(unittest.TestCase):
    def test_upstream_font_notices_are_complete_pinned_texts(self):
        for name,digest in [
            ("Inter-OFL.txt","262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a"),
            ("JetBrainsMono-OFL.txt","a76abf002c49097d146e86740a3105a5d00450b1592e820a1109a8c5680cd697")]:
            with self.subTest(name=name):
                document=(ROOT/"packaging/notices"/name).read_bytes().replace(b"\r\n",b"\n")
                self.assertEqual(hashlib.sha256(document).hexdigest(),digest)
        self.assertIn("Zed Industries",(ROOT/"apps/candel-desktop/GPUI-LICENSE-APACHE").read_text(encoding="utf-8"))

    def test_windows_installer_sources_resolve_to_deposited_notices(self):
        iss=ROOT/"packaging/windows/candel.iss"
        entries=re.findall(r'^Source: "(.*?)"; DestDir: "\{app\}\\notices"; Flags: ignoreversion\s*$',
                           iss.read_text(),re.M)
        got={(iss.parent/p.replace("\\","/")).resolve() for p in entries}
        self.assertEqual(got,{ROOT/f for f in FILES})
        self.assertTrue(all(f.is_file() for f in got))

    def test_macos_and_linux_recipe_stage_real_notice_sources(self):
        for builder,dst in [
            ("packaging/linux/build-packages.sh","$app/usr/share/doc/candel-desktop/"),
            ("packaging/macos/build-dmg.sh","$app/Resources/")]:
            with self.subTest(builder=builder):
                lines=(ROOT/builder).read_text(encoding="utf-8").replace("\\\n"," ").splitlines()
                inputs=set()
                for line in lines:
                    if line.lstrip().startswith("install -m 644"):
                        args=shlex.split(line)
                        if args[-1]==dst:inputs.update(a.removeprefix("$root/") for a in args[3:-1])
                self.assertTrue(FILES<=inputs, f"missing notice(s): {FILES-inputs}")

if __name__=="__main__":unittest.main()
