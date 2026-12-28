/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
/* Candel | AGPL-3.0-or-later. Directory metadata is not evidence of price entitlements. */
import {TD,CB,MarketError,fetchSource,mapTD,instrument,textField,defaultCrypto} from './market.mjs';
function parseQuery(raw){const q=textField(raw,130);if(!q)throw new MarketError('query','Enter a symbol or company name.');const segments=q.split('@');if(segments.length>2||!segments[0].trim()||(segments.length>1&&!segments[1].trim()))throw new MarketError('query','Use symbol@MIC or enter a company name.');return {term:segments[0].trim(),venue:segments[1]?.trim().toUpperCase()||''};}
function same(row,venue){return !venue||row.mic.toUpperCase()===venue||row.exchange.toUpperCase()===venue;}
export const canon=s=>s.normalize('NFKD').replace(/\p{M}/gu,'').toLowerCase().trim();
export function parseRows(raw,sep=',',limit=350000){
  if(typeof raw!=='string')throw new MarketError('format','Expected textual data.');
  raw=raw.replace(/^\uFEFF/,'');let out=[],row=[],cell='',quoted=false,closed=false;
  const finish=()=>{row.push(cell);if(row.some(s=>s.length>0))out.push(row);if(out.length>limit)throw new MarketError('size','Too many rows in this source.');cell='';row=[];closed=false;};
  for(let i=0;i<raw.length;i++){
    const c=raw[i];if(quoted){if(c==='"'){if(raw[i+1]==='"'){cell+='"';i++;}else{quoted=false;closed=true;}}else cell+=c;continue;}
    if(c===sep){row.push(cell);cell='';closed=false;}else if(c==='\r'||c==='\n'){if(c==='\r'&&raw[i+1]==='\n')i++;finish();}
    else if(c==='"'&&!cell&&!closed){quoted=true;}
    else if(closed||c==='"'){throw new MarketError('format','Malformed quoted field in the source data.');}
    else cell+=c;
  }
  if(quoted)throw new MarketError('format','Incomplete quoted source data.');if(cell||row.length||closed)finish();
  return out;
}
export function unpackDirectory(csv,kind){
  const rows=parseRows(csv,';'),headers=rows.shift()||[],idx=k=>headers.indexOf(k),indexes=['symbol','name','currency','exchange','mic_code','country'].map(idx);
  if(indexes.some(n=>n<0)||!rows.length)throw new MarketError('format','The reference directory is missing fields or rows.');
  const typeIndex=idx('type'),out=[];let skipped=0;
  for(const row of rows){const [s,n,c,x,m,co]=indexes.map(i=>row[i]);if(!s||!n||!x){skipped++;continue;}const item=instrument('twelve',s,n,x,m,co,c,typeIndex>=0?row[typeIndex]:(kind==='etf'?'ETF':'Listed security'));if(!item){skipped++;continue;}out.push([item.symbol,item.name,item.currency,item.exchange,item.mic,item.country,item.type]);}
  if(!out.length)throw new MarketError('empty','This directory contains no usable listings.');
  return {rows:out,skipped,asOf:Date.now()};
}
const packedToItem=r=>instrument('twelve',r[0],r[1],r[3],r[4],r[5],r[2],r[6]);
export function searchDirectory(groups,raw,page=0,pageSize=30){
  const {term,venue}=parseQuery(raw),q=canon(term);const ranked=[[],[],[],[]],seen=new Set();let duplicates=0;
  for(const g of groups){
    for(const row of g.rows){
      if(venue&&row[3].toUpperCase()!==venue&&row[4].toUpperCase()!==venue)continue;
      const s=canon(row[0]),n=canon(row[1]);let tier;
      if(s===q)tier=0;else if(s.startsWith(q))tier=1;else if(n.startsWith(q))tier=2;else if(n.includes(q)||s.includes(q))tier=3;else continue;
      const key=JSON.stringify([row[0],row[3],row[4],row[2]]);if(seen.has(key)){duplicates++;continue;}seen.add(key);ranked[tier].push(row);
    }
  }
  const combined=ranked.flat();const validPage=Math.max(0,Math.min(Math.floor(Number(page)||0),Math.max(0,Math.ceil(combined.length/pageSize)-1)));
  return {items:combined.slice(validPage*pageSize,(validPage+1)*pageSize).map(packedToItem),total:combined.length,page:validPage,pageSize,duplicates};
}
export function parseSuggestions(data,venue=''){
  if(!data||(!Array.isArray(data.data)))throw new MarketError('format','The listing source did not return results.');
  const items=[],seen=new Set();
  for(const o of data.data){const i=mapTD(o);if(!i||seen.has(i.id)||!same(i,venue))continue;items.push(i);seen.add(i.id);}
  return items;
}
export async function suggestions(raw,{signal,fetcher}={}){
  const {term,venue}=parseQuery(raw),u=new URL('symbol_search',TD);u.searchParams.set('symbol',term);u.searchParams.set('outputsize','120');
  const data=await fetchSource(u,{signal,fetcher});return {items:parseSuggestions(data,venue),capped:data.data.length>=120};
}
export async function exactStocks(raw,{signal,fetcher}={}){
  const {term,venue}=parseQuery(raw),u=new URL('stocks',TD);u.searchParams.set('symbol',term);if(venue)u.searchParams.set('mic_code',venue);
  const data=await fetchSource(u,{signal,fetcher});return parseSuggestions(data,venue).filter(x=>canon(x.symbol)===canon(term));
}
export function parsePairs(raw){
  if(!Array.isArray(raw))throw new MarketError('format','Coinbase returned an invalid product list.');
  const pairs=[],seen=new Set();
  for(const p of raw){if(p?.status!=='online'||p.trading_disabled===true||!p.base_currency||!p.quote_currency||p.id!==p.base_currency+'-'+p.quote_currency)continue;
    const i=instrument('coinbase',p.id,p.display_name||p.id,'Coinbase Exchange','','',p.quote_currency,'Crypto spot');if(i&&!seen.has(i.id)){pairs.push(i);seen.add(i.id);}}
  if(!pairs.length)throw new MarketError('empty','Coinbase reported no available trading pairs.');return pairs;
}
export const getPairs=async(opts={})=>parsePairs(await fetchSource(new URL('products',CB),{maxBytes:4_000_000,...opts}));
export function filterPairs(pairs,q){
  const t=canon(q||'');return (pairs?.length?pairs:[defaultCrypto]).filter(i=>!t||canon(i.symbol).includes(t)||canon(i.name).includes(t));
}
