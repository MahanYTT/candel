#!/usr/bin/env python3
"""Compare every bundled session with independently saved, dated official TWSE editions.

Pass the first OpenAPI and CSV editions positionally. An archive can span several
publication dates: add --oas-edition or --csv-edition as needed. This tool is
offline. It cannot certify trading identity, current price or future coverage.
"""
import argparse
import csv
import hashlib
import io
import json
from datetime import date
from decimal import Decimal, InvalidOperation
from pathlib import Path

COLUMNS = ["date", "symbol", "short_name", "volume", "value", "open", "high", "low", "close", "change", "transactions"]
HEADER = "日期,證券代號,證券名稱,成交股數,成交金額,開盤價,最高價,最低價,收盤價,漲跌價差,成交筆數"
API_FIELDS = ["Date", "Code", "Name", "TradeVolume", "TradeValue", "OpeningPrice", "HighestPrice", "LowestPrice", "ClosingPrice", "Change", "Transaction"]
ECONOMICS = ("open", "high", "low", "close", "volume", "transactions")
API = "https://openapi.twse.com.tw/v1/exchangeReport/STOCK_DAY_ALL"
CSV = "https://www.twse.com.tw/exchangeReport/STOCK_DAY_ALL?response=open_data"
LICENSE = "https://data.gov.tw/en/license"
DATASET = "https://data.gov.tw/en/datasets/11549"
MAX_FILE = 8 * 1024 * 1024


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def load(path):
    with path.open("rb") as f:
        data = f.read(MAX_FILE + 1)
    require(0 < len(data) <= MAX_FILE, "Empty file or edition above 8 MiB")
    return data


def iso(value):
    require(isinstance(value, str) and len(value) == 7 and value.isascii() and value.isdigit(), "Invalid ROC session date")
    return date(int(value[:3]) + 1911, int(value[3:5]), int(value[5:7])).isoformat()


def number(value):
    if value in ("", "--", None):
        return None
    require(isinstance(value, str), "Published numeric field has unexpected type")
    try:
        result = Decimal(value)
    except InvalidOperation as error:
        raise ValueError("Invalid reported number") from error
    require(result.is_finite(), "Nonfinite reported number")
    return result


def economic_facts(record):
    return tuple(number(record[field]) for field in ECONOMICS)


def add_edition(index, data, resource, selected):
    if resource == API:
        rows = json.loads(data)
        require(isinstance(rows, list) and 0 < len(rows) <= 20000, "Unrecognized OpenAPI rows")
        records = (dict(zip(COLUMNS, (row[k] for k in API_FIELDS), strict=True)) for row in rows)
    else:
        require(resource == CSV, "Unrecognized report resource")
        reader = csv.reader(io.StringIO(data.decode("utf-8-sig"), newline=""), strict=True)
        require(next(reader, None) == HEADER.split(","), "Unrecognized exchange CSV header")
        records = (dict(zip(COLUMNS, row, strict=True)) for row in reader if row)

    seen = set()
    for i, record in enumerate(records):
        require(i < 20000, "Too many rows in exchange edition")
        key = (resource, record["symbol"], iso(record["date"]))
        require(key not in seen, "Duplicate listing and date in one official edition")
        seen.add(key)
        if record["symbol"] not in selected:
            continue
        observed = record["short_name"], economic_facts(record)
        require(key not in index or index[key] == observed, "Conflicting editions for the same resource, listing and date")
        index[key] = observed


def verify(doc, editions):
    require(doc["source"] == "twse_open_data" and doc["dataset_url"] == DATASET and doc["license_url"] == LICENSE, "Unknown data license or source")
    require(doc["issuer_dataset_url"] == "https://data.gov.tw/en/datasets/18419" and "OpenFIGI" in doc["reference_attribution"], "Missing issuer/reference provenance")
    selected = {listing["symbol"] for listing in doc["listings"]}
    require(selected == {"2330", "1623"} and len(selected) == len(doc["listings"]), "Unknown or duplicate selected listing")
    index = {}
    evidence = []
    for resource, data in editions:
        add_edition(index, data, resource, selected)
        evidence.append({"resource_url": resource, "sha256": hashlib.sha256(data).hexdigest()})
    count = 0
    listings = {}
    for listing in doc["listings"]:
        sym = listing["symbol"]
        require((listing["mic_code"], listing["currency"], listing["instrument_type"]) == ("XTAI", "TWD", "Common Stock"), "Unexpected listing identity")
        require(len(listing["venue_figi"]) == 12 and listing["venue_figi"].startswith("BBG"), "Missing separately verified venue FIGI")
        dates = []
        for session in listing["sessions"]:
            when = session["date"]
            key = (session["resource_url"], sym, when)
            require(key in index, f"No matching edition for XTAI:{sym} {when} at its credited URL")
            require(session["dataset_url"] == DATASET and session["volume_unit"] == "shares", "Incorrect session credit/unit")
            require(index[key] == (listing["short_name"], economic_facts(session)), f"Official name, OHLC, shares or trades disagree for XTAI:{sym} {when}")
            dates.append(when)
            count += 1
        require(dates and dates == sorted(set(dates)), "Unordered, repeated or absent session dates")
        listings[sym] = dates
    return {"sessions_exact": count, "listings": listings, "fields": "OHLC, observed shares and transaction counts", "editions": evidence}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("site_json", type=Path)
    parser.add_argument("oas_json", type=Path)
    parser.add_argument("exchange_csv", type=Path)
    parser.add_argument("--oas-edition", type=Path, action="append", default=[])
    parser.add_argument("--csv-edition", type=Path, action="append", default=[])
    opt = parser.parse_args()
    require(len(opt.oas_edition) + len(opt.csv_edition) <= 5000, "Too many source editions")
    site = load(opt.site_json)
    files = [(API, opt.oas_json), (CSV, opt.exchange_csv)]
    files.extend((API, f) for f in opt.oas_edition)
    files.extend((CSV, f) for f in opt.csv_edition)
    report = verify(json.loads(site), ((resource, load(f)) for resource, f in files))
    report["site_asset_sha256"] = hashlib.sha256(site).hexdigest()
    print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
