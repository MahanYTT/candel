"""Assemble the public site from Git-tracked source, with external display restricted by default."""
import argparse
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "apps/candel-site"


def build(out, coinbase_rights=False):
    out = Path(out).absolute()
    if out == SOURCE or out.is_relative_to(SOURCE):
        raise ValueError("the output directory must be outside the source tree")
    if out.exists() and (not out.is_dir() or any(out.iterdir())):
        raise ValueError("select an empty/new output directory; this command never deletes an existing site")
    tracked = subprocess.check_output(
        ["git", "ls-files", "-z", "--", "apps/candel-site"], cwd=ROOT
    ).decode("utf-8").split("\0")
    rels = [Path(p).relative_to("apps/candel-site") for p in tracked if p]
    for path in rels:
        src = SOURCE / path
        if not src.is_file() or src.is_symlink() or not src.resolve().is_relative_to(SOURCE.resolve()):
            raise ValueError(f"unusable or redirecting source asset: {path}")
    if not {Path("app/index.html"), Path("mobile/index.html"), Path("open-data/twse-observations.json"), Path("open-data/twse-daily-report.json"), Path("open-data/tpex-venue-evidence.json"), Path("open-data/tpex-complete-codes.json"), Path("open-data/tpex-all-issues.json"), Path("reports/taiwan/index.html"), Path("reports/tpex/index.html")} <= set(rels):
        raise ValueError("the current public market routes and attributed exchange observations must be tracked")
    out.mkdir(exist_ok=True, parents=True)
    for path in rels:
        target = out / path
        target.parent.mkdir(parents=True, exist_ok=True)
        src = SOURCE / path
        if path.as_posix() in ("app/index.html", "mobile/index.html"):
            doc = src.read_text(encoding="utf-8")
            gate = 'data-candel-spot="restricted"'
            if doc.count(gate) != 1:
                raise ValueError(f"missing explicit public spot-data policy: {path}")
            if coinbase_rights:
                doc = doc.replace(gate, 'data-candel-spot="licensed"')
            target.write_text(doc, encoding="utf-8", newline="\n")
        else:
            shutil.copyfile(src, target)
    for mandatory in ("LICENSE", "NOTICE"):
        shutil.copyfile(ROOT / mandatory, out / mandatory)
    if (out / "app/wasm-bridge.js").exists():
        raise ValueError("archived simulation UI is not a public production asset")
    print(f"Static build: {len(rels)} tracked files; Coinbase public display " +
          ("operator-enabled" if coinbase_rights else "disabled") + "; no deploy performed.")
    return out


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=Path("_site"))
    parser.add_argument("--coinbase-rights-confirmed", action="store_true",
                        help="include optional spot data only for an operator deployment with independently established public display rights")
    args = parser.parse_args()
    build(args.out, args.coinbase_rights_confirmed)
