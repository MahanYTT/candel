"""Private local-only comparison; supply authorized HTML copies of the two NZX board pages
and an independently prepared identity-oracle.tsv. Never bundles records, prices or quote data."""
import argparse,csv,hashlib,json,re
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urlparse
class Instruments(HTMLParser):
    def __init__(self):super().__init__();self.codes=set()
    def handle_starttag(self,tag,attrs):
        if tag!='a':return
        u=urlparse(dict(attrs).get('href',''));m=re.fullmatch(r'/instruments/([A-Za-z0-9._-]+)',u.path)
        if m and u.netloc in ('','www.nzx.com','nzx.com'):self.codes.add(m.group(1))
def board(p):
    data=p.read_bytes()
    if len(data)>8*1024*1024:raise ValueError('expected one board HTML file under 8 MiB')
    x=Instruments();x.feed(data.decode('utf-8-sig'))
    if not x.codes:raise ValueError('no public instrument links in supplied page')
    return x.codes,hashlib.sha256(data).hexdigest()
if __name__=='__main__':
    a=argparse.ArgumentParser(description=__doc__);a.add_argument('main_board',type=Path);a.add_argument('debt_board',type=Path);a.add_argument('oracle',type=Path);p=a.parse_args()
    main,h1=board(p.main_board);debt,h2=board(p.debt_board)
    with p.oracle.open(encoding='utf-8',newline='') as f:vendor={r['symbol']:r['kind'] for r in csv.DictReader(f,delimiter='\t') if r['mic'].upper()=='XNZE'}
    print(json.dumps({'scope':'Supplied documents and local source corpus only; no price or coverage entitlement inferred. Unmatched main-board codes are mixed instruments.','main_sha256':h1,'debt_sha256':h2,'main_board_codes':len(main),'exact_vendor_main_codes':len(main&vendor.keys()),'unmatched_main_codes':len(main-vendor.keys()),'debt_board_codes':len(debt),'on_both_boards':len(main&debt),'vendor_common_stock_on_debt_board':sum(vendor.get(c)=='Common Stock' for c in debt)},indent=2))
