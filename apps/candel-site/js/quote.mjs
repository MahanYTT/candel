/* Candel. A requested regular-session snapshot; never a trade, substitute bar, or clock prediction. */
import {TD,MarketError,fetchSource,priceable,mapTD,dateUtc,notFuture} from './market.mjs';
import {decimal} from './decimal.mjs';
import {nodeReadJson} from './node-reference.mjs';
const bad=(msg)=>{throw new MarketError('integrity',msg);};
const hasUnit=(a,b)=>a.symbol===b.symbol&&a.exchange===b.exchange&&a.mic===b.mic&&a.currency===b.currency&&a.type===b.type;
const pos=x=>{if(typeof x!=='string'||x.length>70||!/^\d+(?:\.\d{1,8})?$/.test(x)||!(decimal(x)?.units>0n))bad('Missing or invalid exact quote price.');return x;};
const checkEpoch=(x,max)=>Number.isSafeInteger(x)&&x>0&&x<=max&&x<=8.64e15;
const state=x=>{if(x!=null&&typeof x!=='boolean')bad('The source returned an invalid exchange-state field.');return x??null;};
const fields=(src,i,received,checked,now)=>{
  if(!priceable(i)||!src||src.symbol!==i.symbol||src.exchange!==i.exchange||src.mic_code!==i.mic||src.currency!==i.currency||
    (src.type!=null&&src.type!==i.type))bad('The source returned a different listing, venue, class or currency.');
  const t=dateUtc(src.datetime,true);
  if(!checkEpoch(received,now+60000)||!checkEpoch(checked,now+60000)||!Number.isFinite(t)||!notFuture(t,true,received))bad('The quote session or retrieval date is invalid.');
  const minute=src.lastMinute??null;
  if(minute!==null&&!checkEpoch(minute,received+60000))bad('The provider minute-bar time is invalid.');
  return {close:pos(src.close),previous:src.previous_close==null?null:pos(src.previous_close),session:src.datetime,received,checked,
    minute,marketOpen:state(src.is_market_open),currency:i.currency,expires:received+60000};
};
export function parseVendorQuote(raw,i,received=Date.now(),checked=received) {
  let minute=null;if(raw?.last_quote_at!=null){const n=raw.last_quote_at;
    if(!/^[1-9]\d{0,14}$/.test(String(n)))bad('The provider minute-bar time is invalid.');
    minute=Number(n)*1000;}
  // Regular-session datetime is the exchange date. "timestamp" is the daily
  // bar open, not a recent trade; it must not replace last_quote_at.
  return fields({...raw,lastMinute:minute},i,received,checked,received);
}
export function parseNodeQuote(raw,i,now=Date.now()) {
  if(!raw||raw.schema_version!==1||raw.provider!=='Twelve Data'||raw.source!=='regular_session_quote'||raw.delayed_possible!==true
    ||raw.listing?.instrument_type!==i.type||raw.state_expires_at_ms!==raw.received_at_ms+60000)bad('The node did not identify a regular-session source snapshot.');
  const l=raw.listing;
  return fields({symbol:l.symbol,exchange:l.exchange,mic_code:l.mic_code,currency:l.currency,type:l.instrument_type,datetime:raw.session_date,
    close:raw.close,previous_close:raw.previous_close,lastMinute:raw.last_minute_at_ms,is_market_open:raw.market_open_at_receipt},i,
    raw.received_at_ms,raw.reference_retrieved_at_ms,now);
}
export function visibleMarketState(q,now=Date.now()){return q&&now>=q.received&&now<q.expires?q.marketOpen:null;}
export async function nodeQuote(i,origin,signal,fetcher=globalThis.fetch) {
  if(!priceable(i))bad('The node quote needs a complete listed identity.');
  const raw=await nodeReadJson('/api/v1/market/quote',{exchange:i.mic,ticker:i.symbol,currency:i.currency,type:i.type},origin,signal,fetcher,22000);
  return parseNodeQuote(raw,i);
}
export async function vendorQuote(i,key,signal,fetcher=globalThis.fetch) {
  if(!priceable(i))bad('A complete sourced ticker, venue, kind and currency are required.');
  if(!key)throw new MarketError('key','Connect your own entitled Twelve Data key before requesting a quote.');
  const isFund=i.type==='ETF',ref=new URL(isFund?'etf':'stocks',TD);
  ref.searchParams.set('symbol',i.symbol);ref.searchParams.set('exchange',i.exchange);
  const registry=await fetchSource(ref,{signal,fetcher,maxBytes:800000});
  const rows=Array.isArray(registry?.data)?registry.data:[];
  let matches=0;for(const row of rows){const hit=mapTD(row,isFund?'ETF':'');if(hit&&hasUnit(hit,i))matches++;}
  if(matches!==1)bad('The provider did not uniquely confirm that listing. No paid quote was requested.');
  const checked=Date.now(),u=new URL('quote',TD);
  for(const [k,v] of Object.entries({symbol:i.symbol,exchange:i.exchange,mic_code:i.mic,interval:'1day',dp:'8',prepost:'false'}))u.searchParams.set(k,v);
  const raw=await fetchSource(u,{key,signal,fetcher,maxBytes:65536});return parseVendorQuote(raw,i,Date.now(),checked);
}
