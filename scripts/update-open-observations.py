#!/usr/bin/env python3
# Candel (https://candel.app) - Copyright (C) 2026 MahanYTT
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Validate the public Taiwan observations offline (default), or explicitly refresh them.

No account, keys, provider demo quotes, exchange website history or orders.
See apps/candel-site/open-data/README.md for sources, attribution and operation.
"""
import argparse
import csv
from datetime import date, datetime, timedelta, timezone
from decimal import Decimal
import io
import json
import os
from pathlib import Path
import re
import shutil
import ssl
import subprocess
import sys
import tempfile
import unicodedata
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "apps/candel-site/open-data/twse-observations.json"
TICKERS = ("2330", "1623")
CSV = "https://www.twse.com.tw/exchangeReport/STOCK_DAY_ALL?response=open_data"
OAS = "https://openapi.twse.com.tw/v1/exchangeReport/STOCK_DAY_ALL"
ISSUERS = "https://mopsfin.twse.com.tw/opendata/t187ap03_L.csv"
FIGI = "https://api.openfigi.com/v3/mapping"
DS = "https://data.gov.tw/en/datasets/11549"
IDS = "https://data.gov.tw/en/datasets/18419"
LICENSE = "https://data.gov.tw/en/license"
DOC = "https://www.openfigi.com/api/documentation"
USE = "https://www.openfigi.com/about/benefits"
LIMITS = {CSV: 4_000_000, OAS: 6_000_000, ISSUERS: 7_000_000, FIGI: 100_000}
MAX_PINNED = 8_000_000
UTC = timezone.utc
TAIPEI = timezone(timedelta(hours=8))
UA = "Candel-OpenObservations/1.0 (+https://candel.app)"
STATIC = {
    "schema_version": 1,
    "source": "twse_open_data",
    "dataset_url": DS,
    "issuer_dataset_url": IDS,
    "issuer_resource_url": ISSUERS,
    "license_url": LICENSE,
    "reference_url": DOC,
    "reference_use_url": USE,
    "reference_attribution": "Trading-venue FIGIs: OpenFIGI (Bloomberg). Exact ticker, XTAI, equity class and TWD were verified through separate filtered and unfiltered public mappings. OpenFIGI did not supply these prices or issuer names.",
}
NO_DATA = (None, "", "--")
CSV_FIELDS = {
    "日期": "Date", "證券代號": "Code", "證券名稱": "Name", "開盤價": "OpeningPrice", "最高價": "HighestPrice",
    "最低價": "LowestPrice", "收盤價": "ClosingPrice", "成交股數": "TradeVolume", "成交筆數": "Transaction",
}
class Invalid(ValueError):
    """No mutation is allowed if a source or stored observation is unverified."""

def require(condition, reason):
    if not condition:
        raise Invalid(reason)

def instant():
    return datetime.now(UTC).replace(microsecond=0).isoformat().replace("+00:00", "Z")

def timestamp(s):
    require(isinstance(s, str) and re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z", s), "invalid observation retrieval timestamp")
    return datetime.strptime(s, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=UTC)

def iso_date(s):
    require(isinstance(s, str) and re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}", s), "invalid ISO exchange date")
    return date.fromisoformat(s)

def observed_date(s, checked, roc=True, max_age=14):
    size = 7 if roc else 8
    require(isinstance(s, str) and len(s) == size and s.isascii() and s.isdigit(), "invalid dated official row")
    year = int(s[:-4]) + (1911 if roc else 0)
    d = date(year, int(s[-4:-2]), int(s[-2:]))
    age = (timestamp(checked).astimezone(TAIPEI).date() - d).days
    require(year >= 1900 and age >= 0 and (max_age is None or age <= max_age), "publication date is future or too far from current listing verification")
    return d.isoformat()

def clean(s, label):
    require(isinstance(s, str) and s == s.strip() and 0 < len(s) <= 256
            and not any(unicodedata.category(c).startswith("C") for c in s), "invalid " + label)
    return s

def price(v):
    require(isinstance(v, str) and re.fullmatch(r"(?:0|[1-9][0-9]{0,15})(?:\.[0-9]{1,8})?", v)
            and Decimal(v) > 0, "invalid or nonpositive published price")
    return v

def units(v):
    require(isinstance(v, str) and re.fullmatch(r"(?:0|[1-9][0-9]{0,19})", v) and int(v) < 2**64, "invalid published share/transaction count")
    return v

def validate_economics(s):
    for k in ("open", "high", "low"):
        if s[k] is not None:
            price(s[k])
    price(s["close"])
    for k in ("volume", "transactions"):
        if s[k] is not None:
            units(s[k])
    o, h, l, c = (None if s[k] is None else Decimal(s[k]) for k in ("open", "high", "low", "close"))
    q, n = (None if s[k] is None else int(s[k]) for k in ("volume", "transactions"))
    require((q or n) and q != 0 and n != 0 and (q is None or n is None or n <= q), "no independently reported trading activity or contradictory share/transaction counts")
    require((h is None or (c <= h and (o is None or o <= h)))
            and (l is None or (c >= l and (o is None or o >= l))), "contradictory published OHLC")

def read_json(raw):
    def pairs(xs):
        d = {}
        for k, v in xs:
            require(k not in d, "duplicate JSON field")
            d[k] = v
        return d
    def nonfinite(_value):
        raise Invalid("nonfinite JSON value")
    return json.loads(raw.decode("utf-8-sig"), object_pairs_hook=pairs, parse_constant=nonfinite)

def select_rows(rows, field, limit):
    require(isinstance(rows, list) and 0 < len(rows) <= limit, "invalid official source row count")
    out = {}
    for r in rows:
        require(isinstance(r, dict), "invalid official record")
        key = r.get(field)
        if key in TICKERS:
            require(key not in out, "ambiguous official listing row: " + key)
            out[key] = r
    require(set(out) == set(TICKERS), "one or more selected listings absent; not replacing previous observations")
    return out

def registry(raw, checked):
    reader = csv.DictReader(io.StringIO(raw.decode("utf-8-sig"), newline=""), strict=True)
    needed = {"公司代號", "公司名稱", "公司簡稱", "英文簡稱", "上市日期", "出表日期"}
    fields = reader.fieldnames or []
    require(len(fields) == len(set(fields)) and needed <= set(fields), "unknown or ambiguous issuer registry header")
    # Discard other records and unrelated columns immediately. No contacts or
    # personal details from the general issuer publication are retained.
    selected = []
    for i, row in enumerate(reader):
        require(i < 5000 and None not in row and all(row[k] is not None for k in needed), "unexpected listed-issuer row")
        if row["公司代號"] in TICKERS:
            selected.append({k: row[k] for k in needed})
    rows = select_rows(selected, "公司代號", 5000)
    out = {}
    for code, r in rows.items():
        out[code] = {"name": clean(r.get("公司名稱"), "issuer legal name"), "short_name": clean(r.get("公司簡稱"), "issuer short name"),
                     "short_name_en": clean(r.get("英文簡稱"), "issuer English abbreviation"),
                     "listed_on": observed_date(r.get("上市日期"), checked, roc=False, max_age=None),
                     "issuer_report_date": observed_date(r.get("出表日期"), checked, max_age=62), "issuer_checked_at": checked}
    return out

def report(raw, url, checked, issuers):
    if url == CSV:
        # The portal's linked CSV has a UTF-8 header; duplicate names must not
        # silently overwrite a preceding field in csv.DictReader.
        reader = csv.DictReader(io.StringIO(raw.decode("utf-8-sig"), newline=""), strict=True)
        fields = reader.fieldnames or []
        require(len(fields) == len(set(fields)) and set(CSV_FIELDS) <= set(fields), "unknown or ambiguous TWSE CSV header")
        rows = []
        for r in reader:
            require(len(rows) < 20_000 and None not in r and all(r[k] is not None for k in CSV_FIELDS), "invalid or too many TWSE CSV rows")
            rows.append({CSV_FIELDS[k]: r[k] for k in CSV_FIELDS})
    else:
        require(url == OAS, "unrecognized report resource")
        rows = read_json(raw)
    chosen = select_rows(rows, "Code", 20_000)
    out = {}
    for k, r in chosen.items():
        require(issuers[k]["short_name"] == clean(r.get("Name"), "reported security name"), "exchange/issuer names do not corroborate " + k)
        d = observed_date(r.get("Date"), checked)
        require(issuers[k]["listed_on"] <= d, "observation predates this issuer listing")
        s = {"date": d}
        for target, source in (("open", "OpeningPrice"), ("high", "HighestPrice"), ("low", "LowestPrice"), ("close", "ClosingPrice"),
                               ("volume", "TradeVolume"), ("transactions", "Transaction")):
            require(source in r, "official schema omitted " + source)
            s[target] = None if r[source] in NO_DATA else r[source]
        validate_economics(s)
        s.update(volume_unit="shares", retrieved_at=checked, dataset_url=DS, resource_url=url)
        out[k] = s
    return out

def jobs():
    out = []
    for code in TICKERS:
        shared = {"idType": "TICKER", "idValue": code, "micCode": "XTAI", "marketSecDes": "Equity",
                  "securityType": "Common Stock", "securityType2": "Common Stock", "includeUnlistedEquities": False}
        out.extend([dict(shared, currency="TWD"), shared])
    return out

def valid_figi(s):
    if not isinstance(s, str) or not re.fullmatch(r"[A-Z]{2}G[A-Z0-9]{8}[0-9]", s):
        return False
    total = 0
    for i, c in enumerate(s[:11]):
        n = (ord(c) - ord("A") + 10 if "A" <= c <= "Z" else int(c)) * (2 if i % 2 else 1)
        total += (n // 10) + (n % 10)
    return int(s[-1]) == (-total) % 10

def mapping(raw):
    batches = read_json(raw)
    require(isinstance(batches, list) and len(batches) == 2*len(TICKERS), "unexpected OpenFIGI mapping envelope")
    out = {}
    for i, code in enumerate(TICKERS):
        matches = []
        for job in batches[2*i:2*i+2]:
            require(isinstance(job, dict) and "error" not in job and "warning" not in job
                    and isinstance(job.get("data"), list) and len(job["data"]) == 1, "currency-filtered venue listing not uniquely confirmed for " + code)
            r = job["data"][0]
            require(isinstance(r, dict) and r.get("ticker") == code and r.get("exchCode") == "TT (Taiwan Stock Exchange)"
                    and r.get("securityType") == "Common Stock" and r.get("securityType2") == "Common Stock"
                    and r.get("marketSector") == "Equity", "incorrect venue or instrument mapping for " + code)
            ids = tuple(r.get(k) for k in ("figi", "compositeFIGI", "shareClassFIGI"))
            require(all(valid_figi(f) for f in ids) and len(set(ids)) == 3, "missing or reused venue/composite/share FIGI")
            matches.append(ids)
        require(matches[0] == matches[1], "the TWD and unrestricted-currency venue references disagree")
        out[code] = matches[0][0]
    require(len(set(out.values())) == len(out), "different selected stocks share an identifier")
    return out

IDENTITY_KEYS = {"symbol", "exchange", "mic_code", "currency", "instrument_type", "name", "short_name", "short_name_en",
                 "listed_on", "issuer_report_date", "issuer_checked_at", "venue_figi", "reference_checked_at"}
SESSION_KEYS = {"date", "open", "high", "low", "close", "volume", "volume_unit", "transactions", "retrieved_at", "dataset_url", "resource_url"}
def attribution(listings):
    years = sorted({s["date"][:4] for l in listings for s in l["sessions"]} | {l["issuer_report_date"][:4] for l in listings})
    return ("Source: Taiwan Stock Exchange Corporation; Securities and Futures Bureau, Financial Supervisory Commission, Taiwan (" + ", ".join(years)
            + "), Daily Trading Information of Listed Stocks (TWSE STOCK_DAY_ALL, Taiwan Government Open Data Platform 11549)"
            + " and Basic Information of Listed Companies (TWSE t187ap03_L, dataset 18419). Selected records, dates and column names"
            + " normalized by Candel. Made available under the Open Government Data License, version 1.0; no endorsement implied.")

def validate(doc):
    require(isinstance(doc, dict) and set(doc) == set(STATIC) | {"generated_at", "listings", "attribution"}, "unexpected saved observation structure")
    require(all(doc[k] == v for k, v in STATIC.items()) and type(doc["schema_version"]) is int, "unrecognized saved source, attribution, or schema version")
    generated = timestamp(doc["generated_at"])
    listings = doc["listings"]
    require(isinstance(listings, list) and len(listings) == len(TICKERS), "unexpected listing count")
    figis = set()
    for code, l in zip(TICKERS, listings):
        require(isinstance(l, dict) and set(l) == IDENTITY_KEYS | {"sessions"} and l["symbol"] == code
                and (l["exchange"],l["mic_code"],l["currency"],l["instrument_type"]) == ("TWSE","XTAI","TWD","Common Stock")
                and valid_figi(l["venue_figi"]) and l["venue_figi"] not in figis, "unrecognized, ambiguous, or corrupt listing identity")
        figis.add(l["venue_figi"])
        for f in ("name", "short_name", "short_name_en"):
            clean(l[f], f)
        ref_at = timestamp(l["reference_checked_at"])
        company_at = timestamp(l["issuer_checked_at"])
        issue = iso_date(l["listed_on"])
        published_company = iso_date(l["issuer_report_date"])
        require(ref_at <= generated and company_at <= generated and issue <= published_company <= company_at.astimezone(TAIPEI).date(),
                "invalid registry/reference chronology")
        ss = l["sessions"]
        require(isinstance(ss, list) and 1 <= len(ss) <= 2500, "missing or too many saved sessions")
        previous = ""
        for s in ss:
            require(isinstance(s, dict) and set(s) == SESSION_KEYS and s["dataset_url"] == DS and s["resource_url"] in (CSV,OAS)
                    and s["volume_unit"] == "shares", "unexpected saved session provenance or units")
            day = iso_date(s["date"])
            checked = timestamp(s["retrieved_at"])
            require(previous < s["date"] and issue <= day <= checked.astimezone(TAIPEI).date() and checked <= generated,
                    "invalid, repeated or unsorted observation date")
            previous = s["date"]
            validate_economics(s)
    require(doc["attribution"] == attribution(listings), "missing or invalid linked government attribution")
    return doc

def equivalent(a, b):
    # Decimal spelling is not an economic revision. Missing and zero never compare equal.
    return all((None if a[k] is None else Decimal(a[k])) == (None if b[k] is None else Decimal(b[k]))
               for k in ("open", "high", "low", "close", "volume", "transactions"))

def merge(previous, fresh):
    validate(fresh)
    if previous is None:
        return fresh
    validate(previous)
    require(timestamp(previous["generated_at"]) <= timestamp(fresh["generated_at"]), "system clock precedes saved set")
    any_new = False
    for old, new in zip(previous["listings"], fresh["listings"]):
        keys = ("symbol","exchange","mic_code","currency","instrument_type","venue_figi","listed_on","name","short_name","short_name_en")
        require(all(old[k] == new[k] for k in keys), "listing identity or legal name changed; operator review required")
        sessions = {s["date"]: s for s in old["sessions"]}
        for s in new["sessions"]:
            d = s["date"]
            if d in sessions:
                require(equivalent(sessions[d], s), "published revision for " + old["symbol"] + " on " + d + "; operator review required")
            else:
                require(d > old["sessions"][-1]["date"], "an older, previously unobserved session would change retained history; operator review required")
                sessions[d] = s
                any_new = True
        new["sessions"] = [sessions[d] for d in sorted(sessions)]
    # Don't churn a repository with retrieval clocks after harmless repeat lookups.
    if not any_new:
        return previous
    fresh["attribution"] = attribution(fresh["listings"])
    return validate(fresh)

class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None

def fetch(url, payload, transport):
    require(url in LIMITS and ((url == FIGI and payload == jobs()) or (url != FIGI and payload is None)), "unknown outbound request")
    limit = LIMITS[url]
    body = json.dumps(payload, ensure_ascii=True, separators=(",", ":")).encode() if payload is not None else None
    if transport == "auto":
        transport = "curl" if os.name == "nt" else "urllib"
    if transport == "curl":
        tool = shutil.which("curl.exe" if os.name == "nt" else "curl")
        require(tool, "system curl was not found")
        cmd = [tool, "--disable", "--proto", "=https", "--connect-timeout", "8", "--max-time", "24", "--max-filesize", str(limit),
               "--fail", "--silent", "--show-error", "--user-agent", UA, "--write-out", "\n%{http_code}"]
        if body is not None:
            cmd.extend(["--header", "Content-Type: application/json", "--data-binary", "@-"])
        # curl verifies TLS and does not follow redirects. Bounded pipe read even
        # on older curl builds where --max-filesize did not cover chunked bodies.
        p = subprocess.Popen([*cmd, url], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        try:
            if body is not None:
                p.stdin.write(body)
            p.stdin.close()
            raw = p.stdout.read(limit+6)
            require(len(raw) <= limit+4, "upstream response exceeded byte cap")
            rc = p.wait(timeout=27)
            content, sep, status = raw.rpartition(b"\n")
            require(rc == 0 and sep and status == b"200", "public source returned a network/HTTP error (" + (status.decode("ascii", "replace")[:3] if sep else "curl "+str(rc)) + ")")
        finally:
            if p.poll() is None:
                p.kill()
                p.wait()
            if not p.stdin.closed:
                p.stdin.close()
            p.stdout.close()
    else:
        require(transport == "urllib", "unrecognized HTTP transport")
        request = urllib.request.Request(url, data=body, headers={"User-Agent": UA, **({"Content-Type":"application/json"} if body else {})})
        opener = urllib.request.build_opener(NoRedirect(), urllib.request.HTTPSHandler(context=ssl.create_default_context()))
        with opener.open(request, timeout=24) as response:
            require(response.status == 200 and response.geturl() == url, "unexpected HTTP status or redirect")
            if response.headers.get("Content-Length"):
                require(0 < int(response.headers["Content-Length"]) <= limit, "invalid declared response length")
            content = response.read(limit+1)
    require(0 < len(content) <= limit, "empty or oversized upstream resource")
    return content

def collect(get, clock=instant):
    registry_records = registry(get(ISSUERS, None), clock())
    ids = mapping(get(FIGI, jobs()))
    ref_at = clock()
    listings = [dict(symbol=k, exchange="TWSE", mic_code="XTAI", currency="TWD", instrument_type="Common Stock",
                     **registry_records[k], venue_figi=ids[k], reference_checked_at=ref_at, sessions=[]) for k in TICKERS]
    for url in (OAS, CSV):
        raw = get(url, None)
        current = report(raw, url, clock(), registry_records)
        for l in listings:
            s = current[l["symbol"]]
            ref_day = timestamp(ref_at).astimezone(TAIPEI).date()
            require(0 <= (ref_day - iso_date(s["date"])).days <= 14, "current public identity is too far from the price publication")
            prior = next((p for p in l["sessions"] if p["date"] == s["date"]), None)
            if prior is not None:
                require(equivalent(prior, s), "the two official publications disagree for "+l["symbol"]+" on "+s["date"])
            else:
                l["sessions"].append(s)
                l["sessions"].sort(key=lambda row: row["date"])
    return validate(dict(STATIC, listings=listings, generated_at=clock(), attribution=attribution(listings)))

def read_saved(path):
    with path.open("rb") as f:
        raw = f.read(MAX_PINNED+1)
    require(len(raw) <= MAX_PINNED, "observation file exceeded byte cap")
    return validate(read_json(raw))

def update(path, get, clock=instant):
    # Atomic per machine: never race two refreshes; a hard-killed refresh
    # leaves a tiny .lock file (review/remove only if no refresh is active).
    lock = path.with_suffix(path.suffix + ".lock")
    try:
        with lock.open("xb") as f:
            f.write(str(os.getpid()).encode("ascii"))
    except FileExistsError as e:
        raise Invalid("another update holds the observation lock; see the operator README") from e
    temp = None
    try:
        old = read_saved(path) if path.exists() else None
        new = merge(old, collect(get, clock))
        if new is old:
            return False
        data = (json.dumps(new, ensure_ascii=False, indent=2, allow_nan=False) + "\n").encode()
        require(len(data) <= MAX_PINNED, "merged observation file exceeded byte cap")
        with tempfile.NamedTemporaryFile(dir=path.parent, prefix=".twse-observation-", suffix=".tmp", delete=False) as f:
            temp = Path(f.name)
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        read_saved(temp)
        # mkstemp uses 0600; static outputs must also be readable by the web server.
        temp.chmod(0o644)
        os.replace(temp, path)
        return True
    finally:
        if temp is not None:
            temp.unlink(missing_ok=True)
        lock.unlink(missing_ok=True)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="validate committed data; no network (default)")
    mode.add_argument("--update", action="store_true", help="fetch the four fixed public resources and append genuinely new dates")
    parser.add_argument("--transport", choices=("auto","urllib","curl"), default="auto")
    args = parser.parse_args()
    try:
        if args.update:
            changed = update(OUT, lambda url, payload: fetch(url, payload, args.transport))
            print("Updated the pinned observations." if changed else "No new verified session dates; existing bytes preserved.")
        doc = read_saved(OUT)
        for l in doc["listings"]:
            print("XTAI:"+l["symbol"], l["venue_figi"], len(l["sessions"]), "verified session(s); through", l["sessions"][-1]["date"])
        return 0
    except (ValueError, KeyError, TypeError, OSError, csv.Error, subprocess.SubprocessError) as e:
        print("No observations replaced:", str(e), file=sys.stderr)
        return 1

if __name__ == "__main__":
    sys.exit(main())
