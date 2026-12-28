/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
/* Candel | AGPL-3.0-or-later. All financial observations come from their named source. */
import {decimal,compareDecimals,parseFinancialJson} from './decimal.mjs';
export const TD = 'https://api.twelvedata.com/';
export const CB = 'https://api.exchange.coinbase.com/';
export class MarketError extends Error {
  constructor(code, message, retryAt = 0) {super(message); this.name = 'MarketError'; this.code = code; this.retryAt = retryAt;}
}
const error = (code, message, retryAt) => new MarketError(code, message, retryAt);
const cooldown = new Map();
const cleaner = (v, max=200) => typeof v === 'string' && v.length <= max && !/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/.test(v) ? v.trim() : '';
export const textField=cleaner;
export function providerFailure(code, retryAt) {
  const cases={401:['key','A valid Twelve Data key is required.'],403:['entitlement','This data is not available to the connected plan.'],404:['not_found','This source has no matching resource.'],429:['limited','The provider is rate-limiting requests. Wait before retrying.'],414:['invalid','The provider rejected the request.']};
  const item=cases[code] || (code>=500?['service','The provider is temporarily unavailable.']:['provider','The provider could not return this request.']);
  return error(item[0],item[1],retryAt);
}
export function retryAt(header,now=Date.now()) {
  const n=header!=null && /^\d+$/.test(header)?Number(header):NaN;
  const val=Number.isFinite(n)?now+n*1000:Date.parse(header || '');
  return Number.isFinite(val) && val>now?Math.min(val,now+86400000):now+60000;
}
export async function fetchSource(url,{key='',signal,kind='json',maxBytes=2_000_000,timeout=8500,fetcher=globalThis.fetch}={}) {
  const u=new URL(url), trusted=u.origin===new URL(TD).origin;
  if ((!trusted && u.origin!==new URL(CB).origin) || u.protocol!=='https:' || u.username || u.password || u.searchParams.has('apikey') || (key&&!trusted)) throw error('source','Unrecognized source.');
  if (key && (!cleaner(key,256)||/\s/.test(key))) throw error('key','The key format is invalid.');
  const until=cooldown.get(u.origin)||0;
  if(until>Date.now())throw providerFailure(429,until);
  if(signal?.aborted) throw error('cancelled','Request cancelled.');
  const ac=new AbortController();let timed=false;
  const abort=()=>ac.abort();signal?.addEventListener('abort',abort,{once:true});
  const timer=setTimeout(()=>{timed=true;ac.abort()},timeout);
  const headers={Accept:kind==='json'?'application/json':'text/csv'};
  if(key)headers.Authorization='apikey '+key;
  try {
    const res=await fetcher(u.href,{method:'GET',headers,signal:ac.signal,mode:'cors',credentials:'omit',cache:'no-store',redirect:'error',referrerPolicy:'no-referrer'});
    if(!res.ok){
      const till=res.status===429?retryAt(res.headers.get('Retry-After')):0;if(till)cooldown.set(u.origin,till);
      throw providerFailure(res.status,till);
    }
    const declared=Number(res.headers.get('Content-Length'));
    if(Number.isFinite(declared)&&declared>maxBytes)throw error('size','Source response exceeds the size limit.');
    if(!res.body?.getReader)throw error('unavailable','This browser cannot read the data safely.');
    const rd=res.body.getReader(), d=new TextDecoder('utf-8',{fatal:true});let text='',used=0;
    for(;;){const {done,value}=await rd.read();if(done)break;used+=value.byteLength;if(used>maxBytes){await rd.cancel();throw error('size','Source response exceeds the size limit.');}text+=d.decode(value,{stream:true});}text+=d.decode();
    if(kind==='text')return text;
    let data;try{data=parseFinancialJson(text)}catch{throw error('format','The source returned invalid JSON.');}
    if(data?.status==='error'||(data?.code && !Array.isArray(data))){const code=Number(data.code)||400;const until=code===429?retryAt(res.headers.get('Retry-After')):0;if(until)cooldown.set(u.origin,until);throw providerFailure(code,until);}
    return data;
  }catch(e){if(e instanceof MarketError)throw e;if(signal?.aborted)throw error('cancelled','Request cancelled.');throw error(timed?'timeout':'network',timed?'The source did not respond in time.':'Cannot reach the source. Check your connection or try again later.');}
  finally{clearTimeout(timer);signal?.removeEventListener('abort',abort);}
}
export function instrument(provider,symbol,name,exchange,mic,country,currency,type){
  const [s,n,x,m,cn,cc,t]=[symbol,name,exchange,mic,country,currency,type].map(v=>cleaner(v));
  if(!['twelve','coinbase','csv'].includes(provider)||!s||s.length>64||(!n&&provider!=='twelve')||!x||!t)return null;
  if(provider==='twelve'&&!m&&!x)return null;
  const i={provider,symbol:s,name:n,exchange:x,mic:m,country:cn,currency:cc,type:t};
  i.id=JSON.stringify([provider,s,x,m,cc]);return i;
}
export function readInstrument(o){if(!o||typeof o!=='object')return null;return instrument(o.provider,o.symbol,o.name,o.exchange,o.mic,o.country,o.currency,o.type);}
export const defaultCrypto=instrument('coinbase','BTC-USD','Bitcoin / US Dollar','Coinbase Exchange','','','USD','Crypto spot');
export const equityTypes=/^(?:Common Stock|Preferred Stock|ETF|REIT|American Depositary Receipt|Global Depositary Receipt|Depositary Receipt|Closed-end Fund|Trust|Limited Partnership)$/;
export function mapTD(o,fallbackType=''){
  if(!o || Array.isArray(o))return null;
  return instrument('twelve',o.symbol,o.instrument_name||o.name,o.exchange,o.mic_code,o.country,o.currency,o.instrument_type||o.type||fallbackType);
}
export const TF=Object.freeze({
  '1min':{label:'1m',seconds:60,coinbase:60},'5min':{label:'5m',seconds:300,coinbase:300},'15min':{label:'15m',seconds:900,coinbase:900},'30min':{label:'30m',seconds:1800},'45min':{label:'45m',seconds:2700},'1h':{label:'1h',seconds:3600,coinbase:3600},'2h':{label:'2h',seconds:7200},'4h':{label:'4h',seconds:14400},'6h':{label:'6h',seconds:21600,coinbase:21600},'8h':{label:'8h',seconds:28800},'1day':{label:'1D',seconds:86400,coinbase:86400},'1week':{label:'1W',seconds:604800},'1month':{label:'1M'}
});
export const canFrame=(i,f)=>Object.hasOwn(TF,f)&&(i.provider==='twelve'?f!=='6h':i.provider==='coinbase'?!!TF[f].coinbase:false);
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
  return priceable(i)&&m&&eq(m.symbol,i.symbol)&&eq(m.exchange,i.exchange)&&eq(m.mic_code,i.mic)&&m.currency===i.currency&&m.type===i.type;
}
export function notFuture(t,dateOnly,now=Date.now()){
  const cap=dateOnly?Math.floor(now/86400000)*86400000+86400000:now+60000;
  if(!Number.isSafeInteger(t)||t>cap)throw error('integrity','A bar timestamp exceeds the current provider date or time.');
  return t;
}
export function parseTD(data,i,tf){
  const meta=data?.meta;
  if(!meta||!Array.isArray(data.values))throw error('format','The provider did not return a time series.');
  const eq=(a,b)=>typeof a==='string' && typeof b==='string'&&a.trim().toUpperCase()===b.trim().toUpperCase();
  if(!sameEquity(meta,i)||!eq(meta.interval,tf))throw error('identity','The source returned a different listing, interval or currency. Its prices were not displayed.');
  const dateOnly=['1day','1week','1month'].includes(tf),bars=sortBars(data.values.map(r=>validateBar(notFuture(dateUtc(r?.datetime,dateOnly),dateOnly),r?.open,r?.high,r?.low,r?.close,r?.volume)));
  return {bars,dateOnly,currency:cleaner(meta.currency)||i.currency,source:'Twelve Data',timezone:dateOnly?(cleaner(meta.exchange_timezone)||'exchange calendar'):'UTC',fetchedAt:Date.now()};
}
export function parseCB(data){
  if(!Array.isArray(data))throw error('format','Coinbase returned an invalid candle series.');
  return {bars:sortBars(data.map(r=>{if(!Array.isArray(r)||r.length<6)throw error('format','Coinbase returned an incomplete candle.');const sec=numberOf(r[0],{positive:true});if(sec===null)throw error('integrity','Invalid venue bar time.');return validateBar(notFuture(sec*1000,false),r[3],r[2],r[1],r[4],r[5]);})),dateOnly:false,source:'Coinbase Exchange',timezone:'UTC',fetchedAt:Date.now()};
}
export async function history(i,tf,key='',signal,fetcher){
  if(!canFrame(i,tf))throw error('interval','This source does not offer that interval.');
  if(i.provider==='twelve'){
    if(!priceable(i))throw error('identity','This directory entry has no verified stock or ETF trading identity, MIC and currency. No prices were requested.');
    if(!key)throw error('key','Connect your Twelve Data key to load this listing’s prices. Searching does not require a key.');
    const u=new URL('time_series',TD);u.searchParams.set('symbol',i.symbol);u.searchParams.set('exchange',i.exchange);if(i.mic)u.searchParams.set('mic_code',i.mic);u.searchParams.set('interval',tf);u.searchParams.set('type',i.type);u.searchParams.set('adjust','none');u.searchParams.set('dp','8');u.searchParams.set('timezone','UTC');u.searchParams.set('order','asc');u.searchParams.set('outputsize','240');
    return parseTD(await fetchSource(u,{key,signal,fetcher}),i,tf);
  }
  const u=new URL('products/'+encodeURIComponent(i.symbol)+'/candles',CB);u.searchParams.set('granularity',String(TF[tf].coinbase));
  const result=parseCB(await fetchSource(u,{signal,fetcher}));result.currency=i.currency;return result;
}
export function stamp(s,t){return s.dateOnly?new Date(t).toISOString().slice(0,10):new Date(t).toISOString().replace('T',' ').slice(0,19)+' UTC';}
export function atPrice(v){return v==null?'Not supplied':Number.isFinite(v)?new Intl.NumberFormat(undefined,{maximumSignificantDigits:9}).format(v):'Unavailable';}
