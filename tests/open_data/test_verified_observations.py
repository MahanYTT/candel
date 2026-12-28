"""Offline contract regressions. Provider-like rows below are GENERATED TEST FIXTURES, never a service."""
from copy import deepcopy
import csv
import importlib.util
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("open_obs", ROOT / "scripts/update-open-observations.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

NOW = "2026-03-16T15:00:00Z"
def dump(x):
    return json.dumps(x, ensure_ascii=False).encode()

def scsv(rows):
    f = io.StringIO(newline="")
    writer = csv.DictWriter(f, fieldnames=list(rows[0]))
    writer.writeheader()
    writer.writerows(rows)
    return f.getvalue().encode()

def fixture_figi(n):
    base = "XZG" + str(n).zfill(8)
    return next(base+str(d) for d in range(10) if m.valid_figi(base+str(d)))

class Fixture:
    def __init__(self):
        self.issuers = [dict(zip(("公司代號","公司名稱","公司簡稱","英文簡稱","上市日期","出表日期"),
                                 (c,"Fixture Company " + c,"F"+c,"EXAMPLE", "20200228","1150315"))) for c in m.TICKERS]
        self.oas = [{"Date":"1150313","Code":c,"Name":"F"+c,"OpeningPrice":"8.50","HighestPrice":"9.00","LowestPrice":"8.45",
                     "ClosingPrice":"8.75","TradeVolume":"9007199254740993","Transaction":"123"} for c in m.TICKERS]
        self.csvrows = [dict(r, Date="1150316") for r in self.oas]
        self.pairs = []
        for i, c in enumerate(m.TICKERS):
            row = {"ticker":c,"exchCode":"TT (Taiwan Stock Exchange)","marketSector":"Equity","securityType":"Common Stock","securityType2":"Common Stock",
                   "figi":fixture_figi(10+3*i),"compositeFIGI":fixture_figi(11+3*i),"shareClassFIGI":fixture_figi(12+3*i)}
            self.pairs.extend([{"data":[deepcopy(row)]} for _ in range(2)])
        self.calls = []
    def fetch(self, url, payload):
        self.calls.append((url,payload))
        if url == m.ISSUERS:
            return scsv(self.issuers)
        if url == m.CSV:
            return scsv([{cn:row[k] for cn,k in m.CSV_FIELDS.items()} for row in self.csvrows])
        if url == m.OAS:
            return dump(self.oas)
        assert url == m.FIGI and payload == m.jobs()
        return dump(self.pairs)
    def collect(self):
        return m.collect(self.fetch, lambda: NOW)

class VerifiedOpenData(unittest.TestCase):
    def setUp(self):
        self.f = Fixture()

    def invalid(self, call):
        with self.assertRaises((m.Invalid,ValueError)):
            call()

    def test_committed_release_bytes_verify_offline(self):
        with patch.object(m, "fetch", side_effect=AssertionError("network not allowed")):
            doc = m.read_saved(m.OUT)
        self.assertEqual([x["symbol"] for x in doc["listings"]],list(m.TICKERS))
        self.assertFalse(any("key=" in str(x) or "twelvedata.com" in str(x) for x in doc.values()))

    def test_distinct_licensed_resources_true_dates_and_precision(self):
        doc=self.f.collect()
        self.assertEqual([(k, v is not None) for k,v in self.f.calls], [(m.ISSUERS,False),(m.FIGI,True),(m.OAS,False),(m.CSV,False)])
        self.assertEqual(len(m.jobs()),4)
        self.assertEqual([(j.get("currency"), j["micCode"], j["idValue"]) for j in m.jobs()],
                         [("TWD","XTAI","2330"),(None,"XTAI","2330"),("TWD","XTAI","1623"),(None,"XTAI","1623")])
        ss=doc["listings"][0]["sessions"]
        self.assertEqual([(s["date"],s["resource_url"]) for s in ss],[("2026-03-13",m.OAS),("2026-03-16",m.CSV)])
        self.assertEqual(ss[1]["volume"],"9007199254740993")
        self.assertEqual(ss[1]["open"],"8.50")
        self.assertEqual(doc["issuer_resource_url"],m.ISSUERS)

    def test_two_resources_agree_on_same_day_without_duplicate_even_if_decimal_spelling_differs(self):
        self.f.csvrows=[dict(r, ClosingPrice="8.7500") for r in self.f.oas]
        doc=self.f.collect()
        self.assertEqual(len(doc["listings"][0]["sessions"]),1)
        self.assertEqual(doc["listings"][0]["sessions"][0]["close"], "8.75")

    def test_two_official_sources_disagree_same_day(self):
        self.f.csvrows=[dict(r, ClosingPrice="8.70") for r in self.f.oas]
        self.invalid(self.f.collect)

    def test_names_join_and_selected_code_must_be_unique(self):
        for mut in ("issuer_duplicate","report_duplicate","report_missing","wrong_short","wrong_ticker"):
            with self.subTest(mut=mut):
                f=Fixture()
                if mut=="issuer_duplicate": f.issuers.append(deepcopy(f.issuers[1]))
                if mut=="report_duplicate": f.csvrows.append(deepcopy(f.csvrows[1]))
                if mut=="report_missing": f.oas.pop()
                if mut=="wrong_short": f.csvrows[1]["Name"]="OTHER"
                if mut=="wrong_ticker": f.oas[0]["Code"]="02330"
                self.invalid(f.collect)

    def test_no_forged_unit_wrong_venue_or_composite_and_no_ambiguous_mappings(self):
        for mut in ("wrong_venue","wrong_type","wrong_ticker","ambiguous","missing","warning","reused","checksum","different_class","another_twd"):
            with self.subTest(mut=mut):
                f=Fixture(); job=f.pairs[0]; row=job["data"][0]
                if mut=="wrong_venue": row["exchCode"]="TT (Taipei Exchange)"
                if mut=="wrong_type": row["securityType2"]="Fund"
                if mut=="wrong_ticker": row["ticker"]="1234"
                if mut=="ambiguous": job["data"].append(deepcopy(row))
                if mut=="missing": job["data"]=[]
                if mut=="warning": job["warning"]="No identifier found."
                if mut=="reused": row["figi"]=row["compositeFIGI"]
                if mut=="checksum": row["figi"]=row["figi"][:-1]+str((int(row["figi"][-1])+1)%10)
                if mut=="different_class": row["shareClassFIGI"]=fixture_figi(100)
                if mut=="another_twd": row["figi"]=fixture_figi(102)
                self.invalid(f.collect)

    def test_missing_numbers_are_not_zero_or_invented(self):
        r=self.f.oas[1];r.update(OpeningPrice="--",LowestPrice=None,TradeVolume="")
        s=self.f.collect()["listings"][1]["sessions"][0]
        self.assertEqual((s["open"],s["low"],s["volume"],s["close"],s["transactions"]), (None,None,None,"8.75","123"))
        for k,bad in (("ClosingPrice","--"),("TradeVolume","0"),("Transaction","0"),("Transaction","-2"),("HighestPrice","8.69"),
                       ("LowestPrice","9.60"),("OpeningPrice",8.5),("ClosingPrice","1e-10"),("HighestPrice","9.000000001"),
                       ("TradeVolume","123.00"),("TradeVolume","1"),("TradeVolume","92233720368547758080")):
            with self.subTest(k=k,bad=bad):
                f=Fixture();f.oas[0][k]=bad
                self.invalid(f.collect)

    def test_strict_dates_future_stale_recycled_symbol_and_taipei_day_boundary(self):
        self.assertEqual(m.observed_date("1150317","2026-03-16T16:00:00Z"),"2026-03-17")
        self.invalid(lambda:m.observed_date("1150317","2026-03-16T15:59:59Z"))
        for d in ("1150317","1150201","1150230","20260316"):
            f=Fixture();f.oas[0]["Date"]=d;self.invalid(f.collect)
        self.f.issuers[0]["上市日期"]="20260315"; self.invalid(self.f.collect)
        self.assertEqual(m.observed_date("1150201",NOW,max_age=62),"2026-02-01")

    def test_dedup_byte_stability_and_provenance_on_repeat(self):
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/"obs.json"
            self.assertTrue(m.update(path,self.f.fetch,lambda:NOW))
            original=path.read_bytes()
            self.assertFalse(m.update(path,self.f.fetch,lambda:"2026-03-16T15:02:00Z"))
            self.assertEqual(original,path.read_bytes())
            self.f.csvrows[0]["ClosingPrice"]="8.70"
            self.invalid(lambda:m.update(path,self.f.fetch,lambda:NOW))
            self.assertEqual(original,path.read_bytes())
            self.assertEqual([p.name for p in path.parent.iterdir()],["obs.json"])

    def test_append_genuinely_new_session_no_dropping_no_retroactive_backfill(self):
        old=self.f.collect(); date3=deepcopy(old)
        for l in date3["listings"]:
            l["sessions"]=l["sessions"][-1:]
            l["sessions"][0].update(date="2026-03-17", retrieved_at="2026-03-17T15:00:00Z")
        date3["generated_at"]="2026-03-17T15:00:00Z"
        added=m.merge(old,date3)
        self.assertEqual([s["date"] for s in added["listings"][0]["sessions"]],["2026-03-13","2026-03-16","2026-03-17"])
        earlier=deepcopy(old); earlier["listings"][0]["sessions"][0]["date"]="2026-03-12"
        self.invalid(lambda:m.merge(old,earlier))
        switched=deepcopy(old); switched["listings"][0]["venue_figi"]=fixture_figi(120)
        self.invalid(lambda:m.merge(old,switched))

    def test_fetch_failure_lock_or_bad_publication_preserves_last_good_bytes(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"obs.json";m.update(p,self.f.fetch,lambda:NOW);original=p.read_bytes()
            def outage(url, request):
                if url==m.CSV: raise OSError("fixture: unavailable")
                return self.f.fetch(url,request)
            with self.assertRaises(OSError):m.update(p,outage,lambda:NOW)
            self.assertEqual(original,p.read_bytes())
            lock=p.with_suffix(".json.lock");lock.write_text("test")
            self.invalid(lambda:m.update(p,outage,lambda:NOW))
            self.assertTrue(lock.exists());self.assertEqual(original,p.read_bytes())

    def test_fail_closed_on_unexpected_json_fields_unit_and_resource(self):
        for field,bad in (("dataset_url","https://invalid.example/"),("resource_url","https://invalid.example/"),("volume_unit","lots"),
                          ("date","2026-03-31"),("retrieved_at","unreported")):
            with self.subTest(field=field):
                x=self.f.collect();x["listings"][0]["sessions"][0][field]=bad
                self.invalid(lambda:m.validate(x))
        self.invalid(lambda:m.read_json(b'{"Date":"1150314","Date":"1150316"}'))
        self.invalid(lambda:m.read_json(b'{"field":NaN}'))

    def test_unknown_outbound_host_method_or_jobs_rejected_before_io(self):
        for url,payload in (("https://invalid.example/",None),(m.CSV,[]),(m.FIGI,None),(m.FIGI,[{"idValue":"not-approved"}])):
            self.invalid(lambda:m.fetch(url,payload,"curl"))
