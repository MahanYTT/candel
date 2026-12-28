#!/usr/bin/env python3
"""Verify Candel's real bundled TWSE OHLC, share volumes and trade counts against local official sources.

No network, unknown-currency inference, price rights claims or input files in a checkout.
This expects matching saved editions, not today's latest source when checking past sessions.
"""
import argparse, csv, hashlib, io, json
from datetime import date
from decimal import Decimal
from pathlib import Path
COLUMNS=["date","symbol","short_name","volume","value","open","high","low","close","change","transactions"]
HEADER="日期,證券代號,證券名稱,成交股數,成交金額,開盤價,最高價,最低價,收盤價,漲跌價差,成交筆數"
API="https://openapi.twse.com.tw/v1/exchangeReport/STOCK_DAY_ALL"
CSV="https://www.twse.com.tw/exchangeReport/STOCK_DAY_ALL?response=open_data"
LICENSE="https://data.gov.tw/en/license"
DATASET="https://data.gov.tw/en/datasets/11549"

def load(path):
    if path.stat().st_size>8*1024*1024: raise ValueError("Unexpected input above 8 MiB")
    return path.read_bytes()
def iso(value):
    if len(value)!=7 or not value.isascii() or not value.isdigit(): raise ValueError("Invalid ROC session date")
    return date(int(value[:3])+1911,int(value[3:5]),int(value[5:7])).isoformat()
def main():
    a=argparse.ArgumentParser(description=__doc__);a.add_argument("site_json",type=Path);a.add_argument("oas_json",type=Path);a.add_argument("exchange_csv",type=Path)
    opt=a.parse_args();site,op,wire=map(load,[opt.site_json,opt.oas_json,opt.exchange_csv])
    payload=json.loads(site);oas=json.loads(op)
    assert payload["source"]=="twse_open_data" and payload["dataset_url"]==DATASET and payload["license_url"]==LICENSE
    assert payload["issuer_dataset_url"]=="https://data.gov.tw/en/datasets/18419" and "OpenFIGI" in payload["reference_attribution"]
    index={}
    def insert(rec,url):
        key=(url,rec["symbol"],iso(rec["date"]))
        if key in index:raise ValueError("Duplicate dated TWSE identity in input")
        index[key]=rec
    for row in oas:
        columns=["Date","Code","Name","TradeVolume","TradeValue","OpeningPrice","HighestPrice","LowestPrice","ClosingPrice","Change","Transaction"]
        insert(dict(zip(COLUMNS,[row[x] for x in columns],strict=True)),API)
    rd=csv.reader(io.StringIO(wire.decode("utf-8-sig"),newline=""))
    assert next(rd)==HEADER.split(",")
    for record in rd:
        if record:insert(dict(zip(COLUMNS,record,strict=True)),CSV)
    count=0; listings={}
    for listing in payload["listings"]:
        sym=listing["symbol"];assert sym not in listings;dates=[]
        assert listing["mic_code"]=="XTAI" and listing["currency"]=="TWD" and listing["instrument_type"]=="Common Stock"
        # FIGI/currency are distinct reference evidence; the OHLC files do not themselves publish them.
        assert len(listing["venue_figi"])==12 and listing["venue_figi"].startswith("BBG")
        for session in listing["sessions"]:
            when=session["date"];reference=index[(session["resource_url"],sym,when)]
            assert session["dataset_url"]==DATASET and session["volume_unit"]=="shares"
            assert reference["short_name"]==listing["short_name"]
            for field in ("open","high","low","close","volume","transactions"):
                assert Decimal(reference[field])==Decimal(session[field]),(sym,when,field)
            dates.append(when);count+=1
        assert dates==sorted(set(dates)) and dates;listings[sym]=dates
    assert set(listings)>={"2330","1623"}
    print(json.dumps({"sessions_exact":count,"listings":listings,"fields":"OHLC, observed shares and transaction counts","official_oas_sha256":hashlib.sha256(op).hexdigest(),"official_csv_sha256":hashlib.sha256(wire).hexdigest(),"site_asset_sha256":hashlib.sha256(site).hexdigest()},sort_keys=True))
if __name__=="__main__":main()
