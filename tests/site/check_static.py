#!/usr/bin/env python3
"""Check all shipped HTML and local module/link targets without contacting the network."""
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urlsplit, unquote
import json
import re
import sys
import os
ROOT=Path(__file__).resolve().parents[2]
SITE=Path(os.environ.get('CANDEL_TEST_SITE_ROOT',str(ROOT/'apps'/'candel-site'))).resolve()
class Page(HTMLParser):
    def __init__(self): super().__init__();self.urls=[];self.ids=[];self.doclang=False;self.label=[]
    def handle_starttag(self,tag,attrs):
        a=dict(attrs)
        if 'id' in a:self.ids.append(a['id'])
        if tag=='html' and a.get('lang'):self.doclang=True
        if tag=='label' and a.get('for'):self.label.append(a['for'])
        for key in ('href','src','action'):
            if a.get(key):self.urls.append(a[key])
def main():
    errors=[];pages={};checked=0
    for p in SITE.rglob('*.html'):
        h=Page();h.feed(p.read_text(encoding='utf-8'));pages[p]=h
        if not h.doclang:errors.append(str(p)+': missing language')
        if len(h.ids)!=len(set(h.ids)):errors.append(str(p)+': duplicate element IDs')
        if any(f not in h.ids for f in h.label):errors.append(str(p)+': orphaned form label')
    def target(source,raw):
        nonlocal checked
        u=urlsplit(raw)
        if u.scheme or u.netloc:return
        if u.path.startswith('/'):dest=(SITE/unquote(u.path).lstrip('/')).resolve()
        elif u.path:dest=(source.parent/unquote(u.path)).resolve()
        else:dest=source
        if not dest.is_relative_to(SITE):errors.append(str(source)+': outside website '+raw);return
        if dest.is_dir():dest=dest/'index.html'
        if not dest.is_file():errors.append(str(source)+': broken '+raw);return
        if dest in pages and u.fragment and u.fragment not in pages[dest].ids:errors.append(str(source)+': invalid anchor '+raw)
        checked+=1
    for src,page in pages.items():
        for u in page.urls:target(src,u)
    for src in SITE.rglob('*.mjs'):
        data=src.read_text(encoding='utf-8')
        for u in re.findall(r"(?:\bfrom\s+|\bimport\s+)(['\"])(\.[^'\"]+)\1",data):target(src,u[1])
        for u in re.findall(r"new URL\((['\"])(\.[^'\"]+)\1,\s*import\.meta\.url\)",data):target(src,u[1])
    manifest=SITE/'mobile'/'manifest.webmanifest'
    m=json.loads(manifest.read_text(encoding='utf-8'))
    for i in m['icons']:target(manifest,i['src'])
    target(manifest,m['start_url'])
    for p in ('index.html','app/index.html','mobile/index.html','docs/index.html','404.html','market.css','favicon.svg','og-card.svg'):
        if not (SITE/p).is_file():errors.append('missing '+p)
    if (SITE/'app'/'wasm-bridge.js').exists():errors.append('Legacy synthetic transport must not ship as the market desk.')
    if errors:print('\n'.join(errors),file=sys.stderr);return 1
    print(f'{len(pages)} static pages, {checked} local link/module targets and the mobile manifest verified.')
    return 0
if __name__=='__main__':raise SystemExit(main())
