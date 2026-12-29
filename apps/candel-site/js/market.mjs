/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
/* Candel | AGPL-3.0-or-later. All financial observations come from their named source. */
import {decimal,compareDecimals,parseFinancialJson} from './decimal.mjs';
export const TD = 'https://api.twelvedata.com/';
export const CB = 'https://api.exchange.coinbase.com/';
export class MarketError extends Error {
  constructor(code, message, retryAt = 0) {super(message); this.name = 'MarketError'; this.code = code; this.retryAt = retryAt;}
}
const error = (code, message, retryAt) => new MarketError(code, message, retryAt);
const cooldown=new Map(),gateListeners=new Set();
const tdOrigin=new URL(TD).origin;
// Same-tab sharing between the desk and its dedicated directory worker. Do not copy URLs,
// query strings, symbols, filenames, account state or keys; the public method set is bounded.
const tdScopes=['provider','stocks','etf','symbol_search','time_series','quote'];
const scopeKey=scope=>scope==='provider'?tdOrigin:tdOrigin+':/'+scope;
export function directoryCooldowns(gates=cooldown,at=Date.now()){
  const out=[];
  for(const scope of tdScopes){
    const held=gates.get(scopeKey(scope));
    if(held?.until>at)out.push({scope,code:held.code,until:held.until,reported:held.reported});
  }
  return out;
}
export function mergeDirectoryCooldowns(list,gates=cooldown,at=Date.now()){
  if(!Array.isArray(list)||list.length>tdScopes.length)return;
  for(const item of list){
    if(!item||!tdScopes.includes(item.scope)||!Number.isSafeInteger(item.until)||item.until<=at||item.until>8640000000000000)continue;
    if(item.scope==='provider'?![418,429].includes(item.code):item.code!==503)continue;
    if((item.reported!==null&&item.reported!==item.until)||(item.code===503&&item.reported===null))continue;
    const key=scopeKey(item.scope),old=gates.get(key);
    if(!old||old.until<item.until||(old.until===item.until&&old.reported===null&&item.reported!==null))
      gates.set(key,{code:item.code,until:item.until,reported:item.reported});
  }
}
export function onDirectoryCooldownChange(notify){gateListeners.add(notify);return ()=>gateListeners.delete(notify);}
const cleaner = (v, max=200) => typeof v === 'string' && v.length <= max && !/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/.test(v) ? v.trim() : '';
export const textField=cleaner;
export function providerFailure(code, retryAt) {
  const cases={418:['limited','The provider is rate-limiting requests. Wait before retrying.'],401:['key','A valid Twelve Data key is required.'],403:['entitlement','This data is not available to the connected plan.'],404:['not_found','This source has no matching resource.'],429:['limited','The provider is rate-limiting requests. Wait before retrying.'],414:['invalid','The provider rejected the request.']};
  const item=cases[code] || (code>=500?['service','The provider is temporarily unavailable.']:['provider','The provider could not return this request.']);
  return error(item[0],item[1],retryAt);
}
// Distinguish an upstream deadline from a local retry policy. Keep only a
// bounded method-family gate, never credentials, queries or user symbols.
function reportedRetryAt(header,now) {
  if(typeof header!=='string')return null;
  const h=header.trim(),max=8640000000000000;
  if(/^\d+$/.test(h))return Math.min(max,now+Number(h)*1000);
  // IMF-fixdate and both obsolete HTTP-date formats.
  if(!/^(?:(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun), \d\d [A-Z][a-z]{2} \d{4} \d\d:\d\d:\d\d GMT|[A-Za-z]+, \d{2}-[A-Z][a-z]{2}-\d{2} \d\d:\d\d:\d\d GMT|(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun) [A-Z][a-z]{2} [ \d]\d \d\d:\d\d:\d\d \d{4})$/.test(h))return null;
  // The obsolete asctime form has no zone suffix, but an HTTP-date is always GMT.
  const date=Date.parse(h+(/^[A-Za-z]{3} /.test(h)?' GMT':''));return Number.isFinite(date)?Math.max(now,date):null;
}
export function retryAt(header,now=Date.now()) {return reportedRetryAt(header,now)??now+60000;}
function routeGate(u){
  let path=u.pathname;
  if(u.origin===new URL(CB).origin){
    if(/^\/products\/[^/]+\/candles$/.test(path))path='/products/:id/candles';
    else if(/^\/products\/[^/]+$/.test(path))path='/products/:id';
  }
  return u.origin+':'+(['/','/stocks','/etf','/symbol_search','/quote','/time_series','/products','/products/:id','/products/:id/candles'].includes(path)?path:'other');
}
function gateError(gate){
  const e=providerFailure(gate.code,gate.until);e.providerRetryAt=gate.reported;e.httpStatus=gate.code;
  if(gate.until>0)e.message+=(gate.reported===null?' Local retry after: ':' Earliest provider retry: ')+new Date(gate.until).toISOString()+'.';
  return e;
}
function effectiveGate(u,gates,at){
  let longest=null;
  for(const scope of [u.origin,routeGate(u)]){
    const held=gates.get(scope);if(!held)continue;
    if(held.until<=at)gates.delete(scope);else if(!longest||held.until>longest.until)longest=held;
  }
  return longest;
}
function failureWithGate(code,header,u,now,gates){
  const limited=code===418||code===429,reported=reportedRetryAt(header,now);
  const until=limited?(reported??now+60000):code===503&&reported!==null?reported:0;
  const key=limited?u.origin:routeGate(u),current=gates.get(key);
  // Concurrent short failures cannot shorten an observed quiet period.
  const gate={code,until,reported:(limited||code===503)?reported:null};
  if(until>now&&(!current||current.until<until||(current.until===until&&current.reported===null&&gate.reported!==null))){
    gates.set(key,gate);
    if(gates===cooldown&&u.origin===tdOrigin)for(const notify of gateListeners){try{notify(directoryCooldowns(gates,now));}catch{/* optional worker may have closed */}}
  }
  return gateError(until>now?(effectiveGate(u,gates,now)||gate):gate);
}
// Bound both declared and actually delivered bytes; never buffer an entire
// same-origin node or external price response before checking its length.
export async function readBoundedText(res,maxBytes) {
  const sizeError=()=>error('size','Source response exceeds the size limit.');
  const declared=res.headers.get('Content-Length');
  if(declared!==null&&(!/^\d+$/.test(declared)||Number(declared)>maxBytes))throw sizeError();
  if(!res.body?.getReader)throw error('unavailable','This browser cannot read the data safely.');
  const rd=res.body.getReader(),decoder=new TextDecoder('utf-8',{fatal:true});
  let text='',used=0;
  try {
    for(;;){
      const {done,value}=await rd.read();if(done)break;
      used+=value.byteLength;
      if(used>maxBytes){await rd.cancel();throw sizeError();}
      try{text+=decoder.decode(value,{stream:true});}catch{await rd.cancel();throw error('format','Invalid source text encoding.');}
    }
    try{return text+decoder.decode();}catch{throw error('format','Invalid source text encoding.');}
  }finally{rd.releaseLock();}
}
export async function fetchSource(url,{key='',signal,kind='json',maxBytes=2_000_000,timeout=8500,fetcher=globalThis.fetch,now=Date.now,gates=cooldown}={}) {
  const u=new URL(url), trusted=u.origin===new URL(TD).origin;
  if ((!trusted && u.origin!==new URL(CB).origin) || u.protocol!=='https:' || u.username || u.password || u.searchParams.has('apikey') || (key&&!trusted)) throw error('source','Unrecognized source.');
  if (key && (!cleaner(key,256)||/\s/.test(key))) throw error('key','The key format is invalid.');
  const held=effectiveGate(u,gates,now());if(held)throw gateError(held);
  if(signal?.aborted) throw error('cancelled','Request cancelled.');
  const ac=new AbortController();let timed=false;
  const abort=()=>ac.abort();signal?.addEventListener('abort',abort,{once:true});
  const timer=setTimeout(()=>{timed=true;ac.abort()},timeout);
  const headers={Accept:kind==='json'?'application/json':'text/csv'};
  if(key)headers.Authorization='apikey '+key;
  try {
    const res=await fetcher(u.href,{method:'GET',headers,signal:ac.signal,mode:'cors',credentials:'omit',cache:'no-store',redirect:'error',referrerPolicy:'no-referrer'});
    const hint=res.headers.get('Retry-After');
    if(!res.ok)throw failureWithGate(res.status,hint,u,now(),gates);
    const text=await readBoundedText(res,maxBytes);
    if(kind==='text')return text;
    if(kind==='reference'){
      // An HTTP-200 transfer can still be a rate/service envelope. Conversely,
      // an incidental Retry-After header alone does not invalidate real CSV.
      if(!/^\s*\{/.test(text))return text;
      if(text.length>65536)throw error('format','Expected a stock or ETF reference directory.');
      let body;try{body=JSON.parse(text);}catch{throw error('format','Expected a stock or ETF reference directory.');}
      if(body?.status==='error'||Number.isInteger(body?.code))throw failureWithGate(Number(body.code)||400,hint,u,now(),gates);
      throw error('format','Expected a stock or ETF reference directory.');
    }
    let data;try{data=parseFinancialJson(text)}catch{throw error('format','The source returned invalid JSON.');}
    if(data?.status==='error'||(data?.code && !Array.isArray(data)))throw failureWithGate(Number(data.code)||400,hint,u,now(),gates);
    return data;
  }catch(e){if(e instanceof MarketError)throw e;if(signal?.aborted)throw error('cancelled','Request cancelled.');throw error(timed?'timeout':'network',timed?'The source did not respond in time.':'Cannot reach the source. Check your connection or try again later.');}
  finally{clearTimeout(timer);signal?.removeEventListener('abort',abort);}
}
export function instrument(provider,symbol,name,exchange,mic,country,currency,type){
  const [s,x,m,cn,cc,t]=[symbol,exchange,mic,country,currency,type].map(v=>cleaner(v));const n=cleaner(name,1024);
  if(!['twelve','coinbase','csv','reference','twse','open_twse'].includes(provider)||!s||s.length>64||(!n&&!['twelve','reference','twse','open_twse'].includes(provider))||!x||!t)return null;
  if(provider==='twelve'&&!m&&!x)return null;
  if(provider==='coinbase'&&!coinbasePair({provider,symbol:s,exchange:x,mic:m,currency:cc,type:t}))return null;
  const i={provider,symbol:s,name:n,exchange:x,mic:m,country:cn,currency:cc,type:t};
  i.id=JSON.stringify([provider,s,x,m,cc,t]);return i;
}
export function readInstrument(o){if(!o||typeof o!=='object')return null;const i=instrument(o.provider,o.symbol,o.name,o.exchange,o.mic,o.country,o.currency,o.type);if(i&&['reference','twse','open_twse'].includes(i.provider)){i.referenceName=cleaner(o.referenceName,512);i.referenceDate=cleaner(o.referenceDate,120);i.referenceOrigin=['twelve','twse','sec','nasdaq_trader'].includes(o.referenceOrigin)?o.referenceOrigin:null;i.classification=o.classification==='listed_issuer'?'listed_issuer':null;if(i.provider==='reference')i.id=JSON.stringify([i.provider,i.symbol,i.exchange,i.mic,i.currency,i.type,i.referenceOrigin,i.classification]);}return i;}
// The currency of a persisted/custom entry is never proof of quote units.
// Coinbase spot product IDs consist of their exact base and quote currencies.
function coinbasePair(i){
  if(i?.provider!=='coinbase'||i.exchange!=='Coinbase Exchange'||i.mic!==''||i.type!=='Crypto spot')return null;
  const pair=/^([A-Z0-9]{1,32})-([A-Z0-9]{1,32})$/.exec(i.symbol);
  return pair&&i.currency===pair[2]?{base:pair[1],quote:pair[2]}:null;
}
export const defaultCrypto=instrument('coinbase','BTC-USD','Bitcoin / US Dollar','Coinbase Exchange','','','USD','Crypto spot');
export const equityTypes=/^(?:Common Stock|Preferred Stock|ETF|REIT|American Depositary Receipt|Global Depositary Receipt|Depositary Receipt|Closed-end Fund|Trust|Limited Partnership)$/;
export function mapTD(o,fallbackType=''){
  if(!o || Array.isArray(o))return null;
  return instrument('twelve',o.symbol,o.instrument_name||o.name,o.exchange,o.mic_code,o.country,o.currency,o.instrument_type||o.type||fallbackType);
}
export const TF=Object.freeze({
  '1min':{label:'1m',seconds:60,coinbase:60},'5min':{label:'5m',seconds:300,coinbase:300},'15min':{label:'15m',seconds:900,coinbase:900},'30min':{label:'30m',seconds:1800},'45min':{label:'45m',seconds:2700},'1h':{label:'1h',seconds:3600,coinbase:3600},'2h':{label:'2h',seconds:7200},'4h':{label:'4h',seconds:14400},'6h':{label:'6h',seconds:21600,coinbase:21600},'8h':{label:'8h',seconds:28800},'1day':{label:'1D',seconds:86400,coinbase:86400},'1week':{label:'1W',seconds:604800},'1month':{label:'1M'}
});
export const canFrame=(i,f)=>!!i&&Object.hasOwn(TF,f)&&(i.provider==='twelve'?f!=='6h':i.provider==='coinbase'?!!TF[f].coinbase:false);
export function numberOf(v,{positive=false,nonnegative=false}={}){
  if(typeof v!=='number' && (typeof v!=='string'|| !/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(v.trim())))return null;
  const n=Number(v);return Number.isFinite(n)&&(!positive||n>0)&&(!nonnegative||n>=0)?n:null;
}
export function validateBar(t,o,h,l,c,v){
  const values=[o,h,l,c].map(decimal),[open,high,low,close]=values,missing=v==null||v==='',vol=missing?null:decimal(v);
  if(!Number.isSafeInteger(t)||Math.abs(t)>8640000000000000||values.some(x=>!x||x.units<=0n)||compareDecimals(low,open)>0||compareDecimals(low,close)>0||compareDecimals(high,open)<0||compareDecimals(high,close)<0||(!missing&&(!vol||vol.units<0n)))throw error('integrity','The source returned an invalid OHLCV bar. No prices were substituted.');
  return {t,o:open.approx,h:high.approx,l:low.approx,c:close.approx,v:vol?.approx??null,raw:{o:open.raw,h:high.raw,l:low.raw,c:close.raw,v:vol?.raw??null}};
}
export function dateUtc(raw,isDate=false){
  if(typeof raw!=='string')return NaN;
  const shape=isDate?/^\d{4}-\d\d-\d\d$/:/^\d{4}-\d\d-\d\d[ T]\d\d:\d\d:\d\d$/;
  if(!shape.test(raw))return NaN;
  const s=isDate?raw+'T00:00:00':raw.replace(' ','T');const t=Date.parse(s+'Z');
  return Number.isFinite(t)&&new Date(t).toISOString().slice(0,19)===s?t:NaN;
}
export function sortBars(bars){
  if(!bars.length)throw error('empty','The provider has no bars for this listing and interval.');
  bars.sort((a,b)=>a.t-b.t);
  for(let i=1;i<bars.length;i++)if(bars[i-1].t===bars[i].t)throw error('integrity','The source returned conflicting or duplicate candle times.');
  return bars;
}
export function priceable(i){
  return !!i&&i.provider==='twelve'&&/^[A-Z0-9]{4}$/i.test(i.mic)&&/^[A-Za-z]{3}$/.test(i.currency)&&!!i.exchange&&equityTypes.test(i.type);
}
export function sameEquity(m,i){
  const eq=(a,b)=>typeof a==='string'&&typeof b==='string'&&a.trim().toUpperCase()===b.trim().toUpperCase();
  return priceable(i)&&m&&m.symbol===i.symbol&&eq(m.exchange,i.exchange)&&eq(m.mic_code,i.mic)&&m.currency===i.currency&&m.type===i.type;
}
const DAY=86400000;
export const sessionFrame=tf=>['1day','1week','1month'].includes(tf);
export function marketTimeLimit(dateOnly,now=Date.now(),zone){
  if(!dateOnly)return now+60000;
  if(zone!==undefined&&zone!==null){
    if(typeof zone!=='string'||zone.length>100||!/^[A-Za-z0-9_/+-]+$/.test(zone))throw error('format','Invalid exchange timezone.');
    try{
      const parts=new Intl.DateTimeFormat('en-US',{timeZone:zone,year:'numeric',month:'2-digit',day:'2-digit',calendar:'gregory',numberingSystem:'latn'}).formatToParts(now);
      const n=k=>Number(parts.find(p=>p.type===k).value);
      return Date.UTC(n('year'),n('month')-1,n('day'));
    }catch{throw error('format','Unrecognized exchange timezone.');}
  }
  // With the timezone genuinely unknown, UTC+14 is the latest calendar date
  // on Earth. UTC tomorrow is impossible at 00:01 UTC, not always eligible.
  return Math.floor((now+14*3600000)/DAY)*DAY;
}
export function checkMarketTime(t,dateOnly,cap){
  if(!Number.isSafeInteger(t)||Math.abs(t)>8640000000000000||t>cap)throw error('integrity','A bar timestamp exceeds the current provider date or time.');
  if(t%(dateOnly?DAY:60000)!==0)throw error('integrity',dateOnly?'A session date is not a UTC-midnight date key.':'The bar did not open on a valid minute boundary.');
  return t;
}
export const notFuture=(t,dateOnly,now=Date.now(),zone)=>checkMarketTime(t,dateOnly,marketTimeLimit(dateOnly,now,zone));
export function parseTD(data,i,tf){
  const meta=data?.meta;
  if(!meta||!Array.isArray(data.values))throw error('format','The provider did not return a time series.');
  const eq=(a,b)=>typeof a==='string' && typeof b==='string'&&a.trim().toUpperCase()===b.trim().toUpperCase();
  if(!sameEquity(meta,i)||!eq(meta.interval,tf))throw error('identity','The source returned a different listing, interval or currency. Its prices were not displayed.');
  if(data.values.length>240)throw error('size','The provider exceeded the requested 240 bars.');
  const dateOnly=sessionFrame(tf),cap=marketTimeLimit(dateOnly,Date.now(),meta.exchange_timezone);
  const bars=sortBars(data.values.map(r=>validateBar(checkMarketTime(dateUtc(r?.datetime,dateOnly),dateOnly,cap),r?.open,r?.high,r?.low,r?.close,r?.volume)));
  return {bars,dateOnly,verifiedListingId:i.id,sourceInterval:tf,currency:cleaner(meta.currency)||i.currency,source:'Twelve Data',timezone:dateOnly?(cleaner(meta.exchange_timezone)||'exchange calendar'):'UTC',fetchedAt:Date.now()};
}
export function parseCB(data,{granularity,start,end}={}){
  if(!Array.isArray(data))throw error('format','Coinbase returned an invalid candle series.');
  // The documented time-range limit is 300. The default unbounded endpoint has
  // historically returned padded windows; only rows in the requested range
  // count. A source may legitimately omit intervals with no trades.
  if(data.length>1000)throw error('size','Coinbase returned too many observations.');
  const bounded=granularity!==undefined;
  if(bounded&&(![60,300,900,3600,21600,86400].includes(granularity)||!Number.isSafeInteger(start)||!Number.isSafeInteger(end)||start>end||start%granularity!==0||(end-start)>=300*granularity))throw error('interval','Invalid Coinbase request window.');
  const bars=[],now=Date.now();
  for(const r of data){
    if(!Array.isArray(r)||r.length!==6)throw error('format','Coinbase returned an incomplete candle.');
    const sec=numberOf(r[0],{positive:true});
    if(!Number.isSafeInteger(sec)||!Number.isSafeInteger(sec*1000)||sec*1000>now+60000||(bounded&&sec%granularity!==0))throw error('integrity','Invalid venue bar time or interval alignment.');
    const bar=validateBar(sec*1000,r[3],r[2],r[1],r[4],r[5]);
    if(bounded&&sec<start)continue; // Coinbase documents pre-start padding.
    if(bounded&&sec>end)throw error('integrity','Coinbase returned a bar after the requested window.');
    bars.push(bar);
  }
  return {bars:sortBars(bars),dateOnly:false,source:'Coinbase Exchange',timezone:'UTC',fetchedAt:now};
}
export async function history(i,tf,key='',signal,fetcher){
  if(!canFrame(i,tf))throw error('interval','This source does not offer that interval.');
  if(i.provider==='twelve'){
    if(!priceable(i))throw error('identity','This directory entry has no verified stock or ETF trading identity, MIC and currency. No prices were requested.');
    if(!key)throw error('key','Connect your Twelve Data key to load this listing’s prices. Searching does not require a key.');
    const u=new URL('time_series',TD);u.searchParams.set('symbol',i.symbol);u.searchParams.set('exchange',i.exchange);if(i.mic)u.searchParams.set('mic_code',i.mic);u.searchParams.set('interval',tf);u.searchParams.set('type',i.type);u.searchParams.set('adjust','none');u.searchParams.set('dp','8');u.searchParams.set('timezone','UTC');u.searchParams.set('order','asc');u.searchParams.set('outputsize','240');
    return parseTD(await fetchSource(u,{key,signal,fetcher}),i,tf);
  }
  const selected=coinbasePair(i);
  if(!selected)throw error('identity','This Coinbase spot pair and quote currency do not match.');
  // Candles themselves contain no symbol or currency. First check the official
  // exact product record, including whether the venue still lists that pair.
  const path='products/'+encodeURIComponent(i.symbol),p=await fetchSource(new URL(path,CB),{signal,fetcher,maxBytes:65536});
  if(p?.id!==i.symbol||p.base_currency!==selected.base||p.quote_currency!==selected.quote)throw error('identity','Coinbase did not verify this product and quote currency.');
  if(p.status!=='online'||p.trading_disabled!==false)throw error('not_found','Coinbase does not report this pair as available for spot trading.');
  const granularity=TF[tf].coinbase,end=Math.floor(Date.now()/1000),start=(Math.floor(end/granularity)-239)*granularity;
  const u=new URL(path+'/candles',CB);
  u.searchParams.set('granularity',String(granularity));u.searchParams.set('start',new Date(start*1000).toISOString());u.searchParams.set('end',new Date(end*1000).toISOString());
  const result=parseCB(await fetchSource(u,{signal,fetcher,maxBytes:512*1024}),{granularity,start,end});
  result.currency=p.quote_currency;result.verifiedListingId=i.id;result.sourceInterval=tf;return result;
}
export function stamp(s,value){
  const t=typeof value==='object'?value.t:value,iso=new Date(t).toISOString();
  if(s.dateOnly)return iso.slice(0,10);
  if(s.timestampPrecision==='ns'&&typeof value?.timestampNs==='string'){
    const ns=BigInt(value.timestampNs),fraction=((ns%1000000000n+1000000000n)%1000000000n).toString().padStart(9,'0');
    return iso.slice(0,19).replace('T',' ')+'.'+fraction+' UTC';
  }
  return iso.slice(0,t%1000?23:19).replace('T',' ')+' UTC';
}
export function atPrice(v){return v==null?'Not supplied':Number.isFinite(v)?new Intl.NumberFormat(undefined,{maximumSignificantDigits:9}).format(v):'Unavailable';}

// A directory's venue label is not sufficient when the two Taiwanese exchanges disagree.
// Only user-selected XTAI vendor rows invoke these local reads. No key, account,
// or query enters the request. Failure/mixed editions must not turn into a paid lookup.
export const needsTaiwanVenue=i=>i?.provider==='twelve'&&typeof i.mic==='string'&&/^(?:XTAI|TWSE)$/i.test(i.mic)&&typeof i.symbol==='string'&&i.symbol.length>0;
const invalidVenue=()=>{throw new MarketError('venue_unavailable','The dated TWSE and Taipei Exchange evidence could not be matched. History, quotes and official-close requests are withheld. Retry while online.');};
export function taiwanVenueIndex(tw,tp,all,now=Date.now()){
  const hex=s=>typeof s==='string'&&/^[a-f0-9]{64}$/.test(s);
  if(!tw||!tp||tw.schema_version!==1||tp.schema_version!==1||tw.dataset_url!=='https://data.gov.tw/en/datasets/11549'||
     tp.dataset_url!=='https://data.gov.tw/en/datasets/11370'||tp.resource_url!=='https://www.tpex.org.tw/web/stock/aftertrading/DAILY_CLOSE_quotes/stk_quote_result.php?l=zh-tw&o=data'||
     tw.resource_url!=='https://www.twse.com.tw/exchangeReport/STOCK_DAY_ALL?response=open_data'||
     tw.license_url!=='https://data.gov.tw/en/license'||tw.license_url!==tp.license_url||
     !/^\d{4}-\d\d-\d\d$/.test(tw.session_date)||tw.session_date!==tp.session_date||!hex(tw.source_sha256)||tw.source_sha256!==tp.twse_source_sha256||!hex(tp.source_sha256))invalidVenue();
  const day=Date.parse(tw.session_date+'T00:00:00Z');
  if(!Number.isFinite(day)||new Date(day).toISOString().slice(0,10)!==tw.session_date)invalidVenue();
  for(const d of [tw,tp]){
    const fetched=Date.parse(d.retrieved_at);
    if(!Number.isFinite(fetched)||fetched>now+300000||day>fetched+8*3600000||!Array.isArray(d.rows)||!d.rows.length||d.rows.length>20000||
       (d.row_count!=null&&d.row_count!==d.rows.length)||!d.attribution)invalidVenue();
  }
  const columns='code,name,open,high,low,close,shares,transactions';
  if(![tw,tp].every(d=>d.row_count===d.rows.length&&Array.isArray(d.fields)&&d.fields.join(',')===columns&&typeof d.attribution==='string'&&d.attribution.includes('Open Government Data License'))||
     !Number.isSafeInteger(tp.source_row_count)||tp.source_row_count<tp.row_count)invalidVenue();
  const indexes=[new Set(),new Set()];for(const [n,d] of [tw,tp].entries())for(const row of d.rows){
    if(!Array.isArray(row)||row.length!==8||typeof row[0]!=='string'||!(n?/^[1-9]\d{3}$/:/^[a-z0-9][a-z0-9._-]{0,31}$/i).test(row[0])||
       typeof row[1]!=='string'||!row[1].trim()||indexes[n].has(row[0]))invalidVenue();
    indexes[n].add(row[0]);
  }
  if(!all||all.schema_version!==1||all.session_date!==tp.session_date||all.retrieved_at!==tp.retrieved_at||
     all.dataset_url!==tp.dataset_url||all.resource_url!==tp.resource_url||all.license_url!==tp.license_url||
     all.source_sha256!==tp.source_sha256||all.twse_source_sha256!==tw.source_sha256||all.source_row_count!==tp.source_row_count||
     !Array.isArray(all.codes)||!all.codes.length||all.codes.length>100000||all.codes.length!==all.source_row_count)invalidVenue();
  const every=new Set();let previous=null;
  for(const code of all.codes){if(typeof code!=='string'||!/^[A-Za-z0-9][A-Za-z0-9._-]{0,31}$/.test(code)||(previous!==null&&code<=previous))invalidVenue();every.add(code);previous=code;}
  for(const code of indexes[1])if(!every.has(code))invalidVenue();
  return {twse:indexes[0],tpex:every,publishedSubset:indexes[1],session:tw.session_date};
}
export function checkTaiwanVenue(i,index){
  if(!needsTaiwanVenue(i))return;
  if(!index)invalidVenue();
  if(index.tpex.has(i.symbol)){
    const both=index.twse.has(i.symbol),e=new MarketError(both?'venue_ambiguous':'venue_conflict',both?
      'Both Taipei Exchange and Taiwan Stock Exchange published '+i.symbol+' on '+index.session+'. The provider venue is ambiguous. No price, quote, or cache was requested.':
      'The Taipei Exchange (TPEx) published '+i.symbol+' on '+index.session+'; the Taiwan Stock Exchange (TWSE) did not list that code in its same-session board. The provider XTAI label conflicts. No XTAI price, quote, or cache was requested.');
    e.inDatedSubset=index.publishedSubset.has(i.symbol);throw e;
  }
}
let venueEvidence=null,venuePromise=null;
export async function loadTaiwanVenueEvidence(origin){
  if(venueEvidence)return venueEvidence;
  if(!venuePromise)venuePromise=(async()=>{
    const c=new AbortController(),timer=setTimeout(()=>c.abort(),8500);
    try{const fetchAsset=async name=>{const r=await fetch(new URL('/open-data/'+name+'.json',origin),{mode:'same-origin',credentials:'omit',cache:'no-store',redirect:'error',referrerPolicy:'no-referrer',signal:c.signal});
      if(!r.ok||!/^application\/json(?:\s*;|$)/i.test(r.headers.get('content-type')||''))invalidVenue();
      return JSON.parse(await readBoundedText(r,1400000));};
      const pair=await Promise.all([fetchAsset('twse-daily-report'),fetchAsset('tpex-venue-evidence'),fetchAsset('tpex-complete-codes')]);return venueEvidence=taiwanVenueIndex(...pair);
    }catch{invalidVenue();}finally{clearTimeout(timer);c.abort();venuePromise=null;}
  })();
  return venuePromise;
}
export function knownTaiwanVenueConflict(i){return !!(needsTaiwanVenue(i)&&venueEvidence?.tpex.has(i.symbol));}
