/* Candel. AGPL-3.0-or-later. Indexes owner-selected reference documents, not price feeds. */
import {canon} from './catalog.mjs';
import {parseUsReference} from './us-reference.mjs';
const id=x=>x.mic+'\u001f'+x.symbol.toUpperCase();
const cmp=(a,b)=>a<b?-1:a>b?1:0;
const cap=(n,lo,hi)=>Math.max(lo,Math.min(hi,n));
export class LocalUsDirectory {
  #files=new Map();#items=[];#last=null;
  import(texts) {
    if(!Array.isArray(texts)||!texts.length||texts.length>2)throw Error('Choose one or both NasdaqTrader symbol directory files.');
    const parsed=texts.map(parseUsReference),seen=new Set(),next=new Map(this.#files);
    for(const f of parsed){if(seen.has(f.scope))throw Error('Choose only one snapshot of each directory. Your previous index was kept.');seen.add(f.scope);next.set(f.scope,f);}
    const ids=new Map();let conflicts=0;
    for(const f of next.values())for(const x of f.rows){const key=id(x);if(ids.has(key)){if(ids.get(key)!==null){ids.set(key,null);conflicts++;}}else ids.set(key,x);}
    const items=[...ids.values()].filter(Boolean).sort((a,b)=>cmp(a.symbol.toUpperCase(),b.symbol.toUpperCase())||cmp(a.mic,b.mic));
    this.#files=next;this.#items=items;this.#last=null;
    return {total:items.length,conflicts,files:[...next.values()].map(({scope,createdLocal,rows,rawRows,excludedTest,unmapped,conflicts})=>({scope,created:createdLocal,rows:rows.length,rawRows,excludedTest,unmapped,conflicts}))};
  }
  page(query='',kind='all',page=0,pageSize=30) {
    if(typeof query!=='string'||query.length>128||!['all','stocks','etfs'].includes(kind)||!Number.isInteger(page)||page<0||!Number.isInteger(pageSize)||pageSize<1||pageSize>100)throw Error('Invalid imported-directory page.');
    const test=canon(query),key=JSON.stringify([test,kind]);let match;
    if(this.#last?.key===key){match=this.#last.match;}else{
      const indexes=[[],[],[]],separator=test.indexOf(':'),explicit=separator>0&&separator<test.length-1,venue=explicit?test.slice(0,separator):'',code=explicit?test.slice(separator+1):test;
      for(let n=0;n<this.#items.length;n++){const x=this.#items[n];if(kind==='stocks'&&x.kind!=='stock'||kind==='etfs'&&x.kind!=='etf')continue;
        if(explicit&&![canon(x.mic),canon(x.exchange)].includes(venue))continue;
        const names=[x.symbol,...x.aliases].map(canon);
        if(!code||names.includes(code))indexes[0].push(n);
        else if(!explicit&&names.some(s=>s.startsWith(code)))indexes[1].push(n);
        else if(!explicit&&canon(x.name).includes(code))indexes[2].push(n);
      }match=indexes.flat();this.#last={key,match};
    }
    const total=match.length,p=cap(page,0,Math.max(0,Math.ceil(total/pageSize)-1));
    return {items:match.slice(p*pageSize,(p+1)*pageSize).map(i=>this.#items[i]),total,page:p};
  }
}
