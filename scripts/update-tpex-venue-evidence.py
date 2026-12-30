#!/usr/bin/env python3
"""Build/check a licensed Taipei Exchange four-digit observation set from an original, operator-selected CSV. No vendor files, contacts, credentials or automatic network."""
import argparse,csv,hashlib,io,json,os,re,tempfile
from datetime import date,datetime,timezone
from pathlib import Path
from importlib.util import spec_from_file_location,module_from_spec
HERE=Path(__file__).resolve().parent
DATA=HERE.parent/"apps"/"candel-site"/"open-data"
OUT=DATA/"tpex-venue-evidence.json"
spec=spec_from_file_location("exchange_validators",HERE/"update-twse-board.py")
base=module_from_spec(spec);spec.loader.exec_module(base)
URL="https://www.tpex.org.tw/web/stock/aftertrading/DAILY_CLOSE_quotes/stk_quote_result.php?l=zh-tw&o=data"
SOURCE="https://data.gov.tw/en/datasets/11370"
HEADER="資料日期,代號,名稱,收盤,漲跌,開盤,最高,最低,均價,成交股數,成交金額,成交筆數,最後買價,最後賣價,發行股數,次日參考價,次日漲停價,次日跌停價".split(",")
def make(path,stamp):
    raw=base.bounded(path)
    ref=base.validate(json.loads(base.bounded(DATA/"twse-daily-report.json")))
    when=base.timestamp(stamp)
    base.need(when<=datetime.now(timezone.utc),"Future retrieval timestamp")
    rd=csv.reader(io.StringIO(raw.decode("utf-8-sig"),newline=""),strict=True)
    base.need(next(rd,None)==HEADER,"Unexpected official TPEx columns")
    all_codes=set();rows=[];dates=set()
    for r in rd:
        base.need(len(r)==18 and re.fullmatch(r"[0-9]{7}",r[0]) and r[1] and r[1] not in all_codes,"Unexpected or duplicate row")
        all_codes.add(r[1]);dates.add(date(int(r[0][:3])+1911,int(r[0][3:5]),int(r[0][5:])).isoformat())
        base.need(len(all_codes)<=100000,"Unexpected publication size")
        if not re.fullmatch(r"[1-9][0-9]{3}",r[1]):continue
        row=[r[1],r[2],*[None if r[i].strip() in {"","--","---"} else r[i] for i in [5,6,7,3,9,11]]]
        base.row_ok(row);rows.append(row)
    day=ref["session_date"]
    base.need(dates=={day} and rows and day<=when.astimezone(base.TAIPEI).date().isoformat(),"Both original exchange editions must have the same valid session date")
    return dict(schema_version=1,session_date=day,retrieved_at=stamp,dataset_url=SOURCE,resource_url=URL,license_url=base.LICENSE,
      attribution=f"Taipei Exchange and Securities and Futures Bureau, Financial Supervisory Commission, Taiwan ({day[:4]}). Over-the-counter Stock Quotes, Taiwan Government Open Data Platform dataset 11370. Candel selected four-digit nonzero-leading codes and retained reported numeric values. Open Government Data License, version 1.0; no endorsement implied.",
      source_sha256=hashlib.sha256(raw).hexdigest(),source_bytes=len(raw),twse_source_sha256=ref["source_sha256"],source_row_count=len(all_codes),fields=base.FIELDS,row_count=len(rows),reported_closes=sum(r[5] is not None for r in rows),rows=rows)
def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--original",type=Path,required=True,help="Original CSV from the resource linked by government dataset 11370")
    parser.add_argument("--retrieved-at",help="UTC retrieval clock for this exact edition, e.g. YYYY-MM-DDTHH:MM:SSZ")
    parser.add_argument("--write",action="store_true",help="Explicitly update read-only asset after all fields/editions validate")
    a=parser.parse_args()
    old=json.loads(OUT.read_text(encoding="utf-8")) if OUT.exists() else None
    stamp=a.retrieved_at if a.write else old["retrieved_at"]
    d=make(a.original,stamp)
    if a.write:
        if old is not None:
            base.need(old["session_date"]<=d["session_date"],"Refusing an older edition")
            if old["session_date"]==d["session_date"]:
                base.need(old["rows"]==d["rows"] and old["source_sha256"]==d["source_sha256"] and old["twse_source_sha256"]==d["twse_source_sha256"],"Contradictory same-session evidence")
                print("Already verified");return
            base.need(len(d["rows"])*5>=len(old["rows"])*4,"More than one fifth of the previous coverage disappeared")
        with tempfile.NamedTemporaryFile(dir=OUT.parent,prefix=".tpex-",suffix=".tmp",delete=False) as fp:
            tmp=Path(fp.name);fp.write((json.dumps(d,ensure_ascii=False,separators=(",",":"))+"\n").encode());fp.flush();os.fsync(fp.fileno())
        try:os.replace(tmp,OUT)
        finally:tmp.unlink(missing_ok=True)
    else:base.need(old==d,"Original TPEx CSV, published fields or same-date XTAI linkage differ")
    print(f'{d["session_date"]}: {d["row_count"]} four-digit codes / {d["source_row_count"]} full publication rows; {d["reported_closes"]} reported closes')
if __name__=="__main__":main()
