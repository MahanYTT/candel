/* Candel. AGPL-3.0-or-later. Indexes owner-selected reference documents, not price feeds. */
import {canon,dottedStockSpelling} from './catalog.mjs';
import {parseUsReference,usFileSpelling as identifier} from './us-reference.mjs';
const id=x=>x.mic+'\u001f'+x.symbol.toUpperCase();
const cmp=(a,b)=>a<b?-1:a>b?1:0;
const cap=(n,lo,hi)=>Math.max(lo,Math.min(hi,n));
export class LocalUsDirectory {
  #files=new Map();#items=[];#spellings=new Map();#last=null;
  import(texts) {
    if(!Array.isArray(texts)||!texts.length||texts.length>2)throw Error('Choose one or both NasdaqTrader symbol directory files.');
    const parsed=texts.map(parseUsReference),seen=new Set(),next=new Map(this.#files);
    for(const f of parsed){if(seen.has(f.scope))throw Error('Choose only one snapshot of each directory. Your previous index was kept.');seen.add(f.scope);next.set(f.scope,f);}
    const ids=new Map();let conflicts=0;
    for(const f of next.values())for(const x of f.rows){const key=id(x);if(ids.has(key)){if(ids.get(key)!==null){ids.set(key,null);conflicts++;}}else ids.set(key,x);}
    const items=[...ids.values()].filter(Boolean).sort((a,b)=>cmp(a.symbol.toUpperCase(),b.symbol.toUpperCase())||cmp(a.mic,b.mic));
    const spellings=new Map();
    for(let i=0;i<items.length;i++){
      for(const name of new Set([items[i].symbol,...items[i].aliases].map(s=>s.toUpperCase()))){
        if(!spellings.has(name))spellings.set(name,[]);
        spellings.get(name).push(i);
      }
    }
    this.#files=next;this.#items=items;this.#spellings=spellings;this.#last=null;
    return {total:items.length,conflicts,files:[...next.values()].map(({scope,createdLocal,rows,rawRows,excludedTest,unmapped,conflicts})=>({scope,created:createdLocal,rows:rows.length,rawRows,excludedTest,unmapped,conflicts}))};
  }
  page(query='',kind='all',page=0,pageSize=30) {
    if(typeof query!=='string'||query.length>128||!['all','stocks','etfs'].includes(kind)||!Number.isInteger(page)||page<0||!Number.isInteger(pageSize)||pageSize<1||pageSize>100)throw Error('Invalid imported-directory page.');
    // Cache the actual spelling: canonical TPC and CQS alias TpC may be
    // different securities on the same exchange. Folding is for lookup only.
    const raw=query.trim(),key=JSON.stringify([raw,kind]);let match,warning=null;
    if(this.#last?.key===key){({match,warning}=this.#last);}else{
      const colon=raw.indexOf(':'),explicit=colon!==-1;
      const venue=explicit?raw.slice(0,colon).trim().toUpperCase():'',code=explicit?raw.slice(colon+1).trim():raw;
      const inKind=r=>kind==='all'||(kind==='etfs'?r.kind==='etf':r.kind==='stock');
      if(explicit&&(!/^[A-Z0-9 ._-]{1,50}$/.test(venue)||!identifier(code)||raw.lastIndexOf(':')!==colon))throw Error('Use EXCHANGE:TICKER.');
      const byVenue=new Map();
      for(const i of (identifier(code)?this.#spellings.get(code.toUpperCase()):null)??[]){
        const r=this.#items[i];
        if(venue&&venue!==r.mic&&venue!==r.exchange.toUpperCase()&&!(venue==='XNAS'&&r.exchange==='NASDAQ'))continue;
        if(!byVenue.has(r.mic))byVenue.set(r.mic,[]);
        byVenue.get(r.mic).push([r.symbol===code?0:r.aliases.includes(code)?1:2,i]);
      }
      if(byVenue.size){
        match=[];
        for(const candidates of byVenue.values()){
          const best=candidates.reduce((n,[v])=>Math.min(n,v),2);
          const winners=candidates.filter(([rank])=>rank===best);
          if(winners.length!==1){
            warning='This US file spelling identifies multiple issues on the same venue. Enter the exact capitalization of its ACT symbol or published alias.';
          }else if(inKind(this.#items[winners[0][1]]))match.push(winners[0][1]);
        }
        match.sort((a,b)=>a-b);
      }else if(explicit||dottedStockSpelling(code))match=[];
      else{
        const test=canon(code),indexes=[[],[]];
        for(let n=0;n<this.#items.length;n++){const x=this.#items[n];if(!inKind(x))continue;
          if(!test||[x.symbol,...x.aliases].some(s=>canon(s).startsWith(test)))indexes[0].push(n);
          else if(canon(x.name).includes(test))indexes[1].push(n);
        }
        match=indexes.flat();
      }
      this.#last={key,match,warning};
    }
    const total=match.length,p=cap(page,0,Math.max(0,Math.ceil(total/pageSize)-1));
    return {items:match.slice(p*pageSize,(p+1)*pageSize).map(i=>this.#items[i]),total,page:p,warning};
  }
}
