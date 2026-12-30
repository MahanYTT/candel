"""Compare native entry points against an independently parsed, local provider census.

Run catalog_check with --cache-dir DIR first; then:
  python crates/candel-feed/tests/reference_oracle.py DIR
  set CANDEL_REFERENCE_CORPUS_DIR=DIR
  cargo test -p candel-feed --test reference_corpus -- --ignored --nocapture

Only public reference metadata in DIR is read or written. Do not commit the files.
"""
import csv
import io
import json
import pathlib
import struct
import sys
import time

ELIGIBLE = {
    "Stock", "Common Stock", "ETF", "Preferred Stock", "REIT", "American Depositary Receipt",
    "Global Depositary Receipt", "Depositary Receipt", "Closed-end Fund", "Trust", "Limited Partnership",
}

def main(directory):
    directory = pathlib.Path(directory)
    counts = dict(received=0, excluded_types=0, unidentifiable=0, duplicates=0, conflicts=0)
    listings, conflicts = {}, set()
    for file, is_etf in (("stocks-v1.cache", False), ("etfs-v1.cache", True)):
        with (directory / file).open("rb") as binary:
            if binary.read(8) != b"CNDRIDX1":
                raise ValueError(f"{file}: expected a native, source-timestamped reference snapshot")
            observed, = struct.unpack("<Q", binary.read(8))
            if not 0 <= time.time() - observed < 2 * 3600:
                raise ValueError(f"{file}: use a recently retrieved snapshot to avoid refresh during comparison")
            feed = csv.DictReader(io.TextIOWrapper(binary, encoding="utf-8-sig", newline=""), delimiter=";", strict=True)
            for record in feed:
                counts["received"] += 1
                kind = "ETF" if is_etf else record["type"]
                if kind not in ELIGIBLE:
                    counts["excluded_types"] += 1
                    continue
                symbol, mic, exchange, currency, name = (record[k] for k in ("symbol","mic_code","exchange","currency","name"))
                # Unlike Candel's parser the oracle imposes no ticker or issuer
                # character whitelist. An eligible symbol with novel punctuation
                # must cause the comparison to fail, not disappear from both sides.
                if (not symbol or not exchange or not mic.isascii() or not mic.isalnum() or len(mic) != 4
                        or len(currency) != 3 or not currency.isascii() or not currency.isalpha()):
                    counts["unidentifiable"] += 1
                    continue
                entry = (symbol, mic, exchange, currency, kind, name)
                identity = (symbol.casefold(), mic.casefold())
                if identity in conflicts:
                    continue
                if identity in listings:
                    if listings[identity] != entry:
                        del listings[identity]
                        conflicts.add(identity)
                        counts["conflicts"] += 1
                    else:
                        counts["duplicates"] += 1
                else:
                    listings[identity] = entry
    with (directory / "identity-oracle.tsv").open("w", encoding="utf-8", newline="") as out:
        writer=csv.writer(out,delimiter="\t")
        writer.writerow(("symbol","mic","exchange","currency","kind","name"))
        for key in sorted(listings):
            writer.writerow(listings[key])
    counts["expected"] = len(listings)
    counts["blank_names"] = sum(not fields[-1] for fields in listings.values())
    print(json.dumps(counts,sort_keys=True))

if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: reference_oracle.py /local/reference-cache")
    main(sys.argv[1])
