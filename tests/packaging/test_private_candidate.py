"""Offline package-shape tests. All payloads here are tiny fixtures, never shipped."""
import hashlib
import pathlib
import sys
import tempfile
import unittest
import warnings
import zipfile

sys.path.insert(0,str(pathlib.Path(__file__).resolve().parents[2]/"scripts"))
import verify_windows_candidate as candidate


def digest(b):
    return hashlib.sha256(b).hexdigest()


class CleanRoomArchiveTests(unittest.TestCase):
    def make(self, root, mutate=None):
        members={name:("test-only-"+name).encode() for name in sorted(candidate.MEMBERS-{"SHA256SUMS.txt"})}
        members["SHA256SUMS.txt"]="".join(digest(b)+"  "+name+"\n" for name,b in members.items()).encode()
        files=list(members.items())
        if mutate:files=mutate(files)
        p=root/"test.zip"
        with warnings.catch_warnings(), zipfile.ZipFile(p,"x",compression=zipfile.ZIP_DEFLATED) as z:
            warnings.simplefilter("ignore", UserWarning)
            for name,b in files:z.writestr(name,b)
        return p

    def unpack(self, how=None, expect=True, change_digest=False):
        with tempfile.TemporaryDirectory() as t:
            root=pathlib.Path(t); f=self.make(root,how); dest=root/"fresh dir with space";dest.mkdir()
            expected="0"*64 if change_digest else digest(f.read_bytes())
            if expect:
                sums=candidate.unpack(f,expected,dest)
                self.assertEqual(set(sums),candidate.MEMBERS-{"SHA256SUMS.txt"})
            else:
                with self.assertRaises((RuntimeError,zipfile.BadZipFile)):
                    candidate.unpack(f,expected,dest)

    def test_exact_members_and_sums(self):self.unpack()
    def test_external_digest_is_mandatory(self):self.unpack(expect=False,change_digest=True)
    def test_refuse_missing_component(self):self.unpack(lambda files:files[1:],False)
    def test_refuse_duplicate_component(self):self.unpack(lambda files:files+[files[0]],False)
    def test_refuse_relabeled_component(self):
        self.unpack(lambda files:[("other.exe" if n=="candel.exe" else n,b) for n,b in files],False)
    def test_refuse_inconsistent_manifest_member_hash(self):
        self.unpack(lambda files:[(n,b+b"changed" if n=="candidate.json" else b) for n,b in files],False)
    def test_refuse_unlisted_legal_notice(self):
        self.unpack(lambda files:[(n,b.replace(b"  Inter-OFL.txt",b"  NoSuchFile.txt")
                                   if n=="SHA256SUMS.txt" else b) for n,b in files],False)

if __name__=="__main__":unittest.main()
