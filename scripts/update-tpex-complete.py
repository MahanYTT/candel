#!/usr/bin/env python3
"""Verify or explicitly regenerate two complete, separately consumable TPEx files.

Use only retained official CSV whose exact digest, session and retrieval clock are
already qualified by update-tpex-venue-evidence.py. Data is never downloaded here.
"""
import argparse
import csv
import hashlib
import io
import json
import os
import runpy
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
OLD = runpy.run_path(str(HERE / "update-tpex-venue-evidence.py"))
DATA = OLD["DATA"]
BASE = OLD["base"]
INDEX = DATA / "tpex-complete-codes.json"
FULL = DATA / "tpex-all-issues.json"


def documents(original):
    dated = json.loads(BASE.bounded(OLD["OUT"]))
    verified = OLD["make"](original, dated["retrieved_at"])
    BASE.need(verified == dated, "First refresh and verify the dated four-digit view from this exact official source")
    raw = BASE.bounded(original)
    BASE.need(hashlib.sha256(raw).hexdigest() == dated["source_sha256"], "Original changed during verification")
    reader = csv.reader(io.StringIO(raw.decode("utf-8-sig"), newline=""), strict=True)
    BASE.need(next(reader, None) == OLD["HEADER"], "Unexpected official TPEx columns")
    rows = []
    for r in reader:
        BASE.need(len(r) == 18, "Unexpected official row")
        row = [r[1], r[2], *[None if r[i].strip() in {"", "--", "---"} else r[i] for i in [5, 6, 7, 3, 9, 11]]]
        BASE.row_ok(row)
        rows.append(row)
    codes = sorted(r[0] for r in rows)
    BASE.need(0 < len(codes) == len(set(codes)) == dated["source_row_count"] <= 100000, "Incomplete or duplicate full edition")
    common = {k: dated[k] for k in ["schema_version", "session_date", "retrieved_at", "dataset_url", "resource_url",
                                     "license_url", "source_sha256", "source_bytes", "twse_source_sha256", "source_row_count"]}
    authority = (f"Taipei Exchange and Securities and Futures Bureau, Financial Supervisory Commission, Taiwan ({dated['session_date'][:4]}). "
                 "Over-the-counter Stock Quotes, Taiwan Government Open Data Platform dataset 11370. ")
    terms = " Open Government Data License, version 1.0; no endorsement implied."
    return {
        INDEX: dict(common, attribution=authority + "Candel retained all published security codes for exchange-identity checks." + terms, codes=codes),
        FULL: dict(common, attribution=authority + "Candel retained eight published fields for every reported issue in this edition." + terms,
                   fields=BASE.FIELDS, row_count=len(rows), reported_closes=sum(r[5] is not None for r in rows), rows=rows)
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--original", required=True, type=Path)
    parser.add_argument("--write", action="store_true", help="Explicitly replace both outputs after provenance/row checks")
    args = parser.parse_args()
    outputs = documents(args.original)
    pending = []
    for path, doc in outputs.items():
        old = json.loads(BASE.bounded(path)) if path.exists() else None
        if not args.write:
            BASE.need(old == doc, f"Original edition differs from {path.name}")
            continue
        if old is not None:
            BASE.need(old["session_date"] <= doc["session_date"], "Refusing an older edition")
            if old["session_date"] == doc["session_date"]:
                BASE.need(old == doc, "Same-date report changed; review the original edition")
                continue
            BASE.need(doc["source_row_count"] * 5 >= old["source_row_count"] * 4, "Over 20% of original issues disappeared")
        content = (json.dumps(doc, ensure_ascii=False, separators=(",", ":")) + "\n").encode()
        BASE.need(len(content) <= BASE.MAX_BYTES, "Complete report exceeds validated client size bound")
        pending.append((path, content))
    temp = []
    try:
        for path, content in pending:
            with tempfile.NamedTemporaryFile(dir=path.parent, prefix=".tpex-complete-", suffix=".tmp", delete=False) as fp:
                temp.append((Path(fp.name), path))
                fp.write(content)
                fp.flush()
                os.fsync(fp.fileno())
        for tmp, path in temp:
            os.replace(tmp, path)
    finally:
        for tmp, _ in temp:
            tmp.unlink(missing_ok=True)
    print(f'{outputs[FULL]["session_date"]}: {len(outputs[INDEX]["codes"])} exact distinct TPEx codes; '
          f'{outputs[FULL]["reported_closes"]} reported closes, no class or currency inferred.')


if __name__ == "__main__":
    main()
