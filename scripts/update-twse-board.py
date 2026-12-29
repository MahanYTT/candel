#!/usr/bin/env python3
"""Check or refresh the entire dated TWSE daily report, with no price entitlements inferred.

The checked-in asset is a single exchange publication, not a universe or a live feed.
--check is offline. --compare checks an independently retained original. Only --update
can use the official public URL and replace the old snapshot, after all rows validate.
"""
import argparse
import csv
from datetime import date, datetime, timedelta, timezone
from decimal import Decimal
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import unicodedata

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "apps/candel-site/open-data/twse-daily-report.json"
DATASET = "https://data.gov.tw/en/datasets/11549"
RESOURCE = "https://www.twse.com.tw/exchangeReport/STOCK_DAY_ALL?response=open_data"
LICENSE = "https://data.gov.tw/en/license"
HEADER = "日期,證券代號,證券名稱,成交股數,成交金額,開盤價,最高價,最低價,收盤價,漲跌價差,成交筆數".split(",")
FIELDS = ["code", "name", "open", "high", "low", "close", "shares", "transactions"]
MAX_BYTES = 4_000_000
COUNT_CAP = 20_000
TAIPEI = timezone(timedelta(hours=8))


def need(test, why):
    if not test:
        raise ValueError(why)


def timestamp(value):
    need(isinstance(value, str) and re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z", value), "Expected a UTC retrieval timestamp")
    return datetime.fromisoformat(value[:-1] + "+00:00")


def credit(year):
    return (f"Taiwan Stock Exchange Corporation and Securities and Futures Bureau, Financial Supervisory Commission, Taiwan ({year}). "
            "Daily Trading Information of Listed Stocks, Taiwan Government Open Data Platform dataset 11549. Candel normalized the publication date and selected columns from the original CSV. "
            "Open Government Data License, version 1.0; no endorsement implied.")


def row_ok(row):
    need(isinstance(row, list) and len(row) == len(FIELDS), "Unexpected row schema")
    code, name, o, h, low, c, volume, trades = row
    need(isinstance(code, str) and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,31}", code), "Unrecognized published security code")
    need(isinstance(name, str) and name == name.strip() and 0 < len(name) <= 200 and not any(unicodedata.category(x).startswith("C") for x in name), "Unrecognized published security name")
    for value in (o, h, low, c):
        need(value is None or (isinstance(value, str) and re.fullmatch(r"(?:0|[1-9][0-9]{0,15})(?:\.[0-9]{1,8})?", value) and Decimal(value) > 0), "Invalid reported price, refusing this edition")
    for value in (volume, trades):
        need(value is None or (isinstance(value, str) and re.fullmatch(r"(?:0|[1-9][0-9]{0,19})", value) and int(value) < 2**64), "Invalid share/transaction count")
    if volume is not None and trades is not None:
        need(int(trades) <= int(volume), "Reported trades exceed reported shares")
    for v in (o, c):
        if v is not None:
            need((h is None or Decimal(v) <= Decimal(h)) and (low is None or Decimal(v) >= Decimal(low)), "Contradictory reported OHLC")
    need(h is None or low is None or Decimal(low) <= Decimal(h), "Reported high is below low")


def validate(doc):
    need(isinstance(doc, dict) and doc.get("schema_version") == 1 and type(doc["schema_version"]) is int and
         doc.get("dataset_url") == DATASET and doc.get("resource_url") == RESOURCE and doc.get("license_url") == LICENSE and doc.get("fields") == FIELDS,
         "Unexpected TWSE report schema or source")
    day = date.fromisoformat(doc["session_date"])
    need(day.isoformat() == doc["session_date"] and date(1990, 1, 1) <= day <= timestamp(doc["retrieved_at"]).astimezone(TAIPEI).date(), "Invalid session date")
    need(doc.get("attribution") == credit(day.year), "Missing or changed source attribution")
    need(isinstance(doc.get("source_sha256"), str) and re.fullmatch(r"[a-f0-9]{64}", doc["source_sha256"]) and
         type(doc.get("source_bytes")) is int and 0 < doc["source_bytes"] <= MAX_BYTES, "Original report digest or size absent")
    rows = doc["rows"]
    need(isinstance(rows, list) and 0 < len(rows) <= COUNT_CAP, "Unexpected number of published records")
    codes = set()
    for row in rows:
        row_ok(row)
        need(row[0] not in codes, "Ambiguous security code in single dated publication")
        codes.add(row[0])
    need(type(doc.get("row_count")) is int and type(doc.get("reported_closes")) is int and doc["row_count"] == len(rows) and
         doc["reported_closes"] == sum(row[5] is not None for row in rows), "Published coverage counts do not match the retained rows")
    return doc


def from_csv(raw, retrieved_at):
    need(isinstance(raw, bytes) and 0 < len(raw) <= MAX_BYTES, "Empty or oversized exchange CSV")
    reader = csv.reader(io.StringIO(raw.decode("utf-8-sig"), newline=""), strict=True)
    need(next(reader, []) == HEADER, "Unrecognized official CSV header")
    rows, day = [], None
    for official in reader:
        need(len(official) == len(HEADER) and len(rows) < COUNT_CAP, "Unexpected CSV row or size; nothing replaced")
        when = official[0]
        need(re.fullmatch(r"[0-9]{7}", when), "No dated official row")
        current = date(int(when[:3]) + 1911, int(when[3:5]), int(when[5:])).isoformat()
        need(day is None or day == current, "A single-edition board cannot label mixed session dates")
        day = current
        rows.append([official[1], official[2], *[None if official[i] in ("", "--") else official[i] for i in (5, 6, 7, 8, 3, 10)]])
    need(day is not None, "No published sessions")
    return validate(dict(schema_version=1, session_date=day, retrieved_at=retrieved_at, dataset_url=DATASET, resource_url=RESOURCE, license_url=LICENSE,
                         attribution=credit(int(day[:4])), source_sha256=hashlib.sha256(raw).hexdigest(), source_bytes=len(raw), fields=FIELDS,
                         row_count=len(rows), reported_closes=sum(row[5] is not None for row in rows), rows=rows))


def bounded(path):
    with path.open("rb") as f:
        data = f.read(MAX_BYTES + 1)
    need(0 < len(data) <= MAX_BYTES, "Empty or oversized verification input")
    return data


def admit(old, candidate):
    if old is None:
        return True
    need(candidate["session_date"] >= old["session_date"], "Refusing an older report")
    if candidate["session_date"] == old["session_date"]:
        need(candidate["rows"] == old["rows"], "Same-date report changed; review the original editions before replacing")
        return False
    need(candidate["row_count"] * 5 >= old["row_count"] * 4, "More than a fifth of the previous report disappeared; review the edition before replacing")
    return True


def update():
    # Reuse the same bounded, TLS-validated, exact-URL transport as the public two-stock archive.
    spec = importlib.util.spec_from_file_location("candel_public_observations", Path(__file__).with_name("update-open-observations.py"))
    transport = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(transport)
    lock = OUT.with_suffix(".json.lock")
    with lock.open("xb") as f:
        f.write(str(os.getpid()).encode("ascii"))
    staged = None
    try:
        old = validate(json.loads(bounded(OUT))) if OUT.exists() else None
        raw = transport.fetch(RESOURCE, None, "auto")
        received = datetime.now(timezone.utc).replace(microsecond=0)
        candidate = from_csv(raw, received.isoformat().replace("+00:00", "Z"))
        age = (received.astimezone(TAIPEI).date() - date.fromisoformat(candidate["session_date"])).days
        need(0 <= age <= 31, "Official edition is too old for an initial board or refresh")
        if not admit(old, candidate):
            return
        with tempfile.NamedTemporaryFile(dir=OUT.parent, prefix=".twse-board-", suffix=".tmp", delete=False) as f:
            staged = Path(f.name)
            f.write((json.dumps(candidate, ensure_ascii=False, separators=(",", ":"), allow_nan=False) + "\n").encode())
            f.flush()
            os.fsync(f.fileno())
        validate(json.loads(bounded(staged)))
        staged.chmod(0o644)
        os.replace(staged, OUT)
    finally:
        if staged is not None:
            staged.unlink(missing_ok=True)
        lock.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="Validate the committed board offline (default)")
    mode.add_argument("--compare", type=Path, help="Compare every retained field, code, date, and digest to an independent original CSV")
    mode.add_argument("--update", action="store_true", help="Explicitly fetch a current board from the one government-linked resource")
    args = parser.parse_args()
    if args.update:
        update()
    saved = validate(json.loads(bounded(OUT)))
    if args.compare:
        need(from_csv(bounded(args.compare), saved["retrieved_at"]) == saved, "Recorded publication did not match the original CSV")
    print(f'{saved["session_date"]}: {saved["row_count"]} exact public rows, {saved["reported_closes"]} reported closes, '
          f'{saved["row_count"]-saved["reported_closes"]} without a close. Original CSV SHA256 {saved["source_sha256"]}.')


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, OSError, csv.Error) as e:
        print("TWSE report unavailable:", e, file=sys.stderr)
        raise SystemExit(1)
