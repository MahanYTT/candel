/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later. */
import {MarketError,validateBar,sortBars,sameEquity,priceable,sessionFrame,marketTimeLimit,checkMarketTime,readBoundedText,retryAt} from './market.mjs';
const requestFrames=Object.freeze({'1min':'1m','5min':'5m','15min':'15m','30min':'30m','45min':'45m','1h':'1h','2h':'2h','8h':'8h','4h':'4h','1day':'1D','1week':'1W','1month':'1M'});
const invalid=(code,message)=>new MarketError(code,message);
export function parseNodeHistory(data,i,tf,mode='provider'){
  if(!['provider','cache'].includes(mode)||!Object.hasOwn(requestFrames,tf))throw invalid('format','Unknown node history source or interval.');
  const cached=mode==='cache',l=data?.listing;
  if(data?.schema_version!==1||data.provider!=='Twelve Data'||data.source!==(cached?'local_cache':'provider')||!l||
    !sameEquity({...l,type:l.instrument_type},i)||data.interval!==tf||!Array.isArray(data.bars))
    throw invalid('identity','The node did not verify this listing, currency, interval and requested source. No data was shown.');
  if(data.bars.length>240)throw invalid('size','The node exceeded the requested 240 bars.');
  const now=Date.now(),dateOnly=sessionFrame(tf);
  if(data.timestamp_kind!==(dateOnly?'session_date':'bar_open')||(data.timezone!=null&&data.timezone!=='UTC'))throw invalid('format','Unknown timestamp convention from the node.');
  const cap=marketTimeLimit(dateOnly,now,data.exchange_timezone);
  const bars=sortBars(data.bars.map(b=>{
    // The node schema uses decimal strings; bare JSON numbers may already
    // have lost source precision when parsed by a web browser. Null volume
    // remains absent and is never exported as zero.
    if(!b||[b.open,b.high,b.low,b.close].some(s=>typeof s!=='string')||(b.volume!=null&&typeof b.volume!=='string'))throw invalid('format','The node did not return exact decimal observations.');
    return validateBar(checkMarketTime(b.timestamp_ms,dateOnly,cap),b.open,b.high,b.low,b.close,b.volume);
  }));
  if(data.as_of_ms!==bars.at(-1).t)throw invalid('format','The source time does not match the final bar.');
  const savedAt=data.saved_at_ms;
  if(cached){
    if(!Number.isSafeInteger(savedAt)||savedAt<=0||savedAt>now+60000||
      data.as_of_ms>marketTimeLimit(dateOnly,savedAt,data.exchange_timezone))throw invalid('format','The cache save time is absent or inconsistent with the source observations.');
  }
  return {bars,dateOnly,verifiedListingId:i.id,sourceInterval:tf,currency:l.currency,source:cached?'Saved Twelve Data history on this Candel node':'Twelve Data via this Candel node',
    observationMode:mode,savedAt:cached?savedAt:null,asOf:data.as_of_ms,timezone:dateOnly?(data.exchange_timezone||'exchange calendar'):'UTC',fetchedAt:now};
}
export async function nodeHistory(i,tf,origin,signal,fetcher=globalThis.fetch,{source='provider',timeoutMs=16000}={}){
  if(!priceable(i))throw invalid('identity','Missing verified stock or ETF identity, MIC or currency.');
  if(!Object.hasOwn(requestFrames,tf))throw invalid('interval','This interval is unavailable from the node.');
  if(!['provider','cache'].includes(source))throw invalid('source','Unknown requested price source.');
  if(signal?.aborted)throw invalid('cancelled','Request cancelled.');
  const url=new URL('/api/v1/market/history',origin);
  if(url.username||url.password||!(url.protocol==='https:'||(url.protocol==='http:'&&['127.0.0.1','[::1]','localhost'].includes(url.hostname))))throw invalid('source','An HTTPS or loopback Candel node is required.');
  url.search=new URLSearchParams({exchange:i.mic,ticker:i.symbol,tf:requestFrames[tf],limit:'240',currency:i.currency,source});
  const ac=new AbortController(),abort=()=>ac.abort();let timed=false;
  const timeout=Number.isInteger(timeoutMs)&&timeoutMs>0&&timeoutMs<=16000?timeoutMs:16000;
  const timer=setTimeout(()=>{timed=true;ac.abort();},timeout);
  signal?.addEventListener('abort',abort,{once:true});
  try{
    const res=await fetcher(url.href,{method:'GET',mode:'same-origin',credentials:'omit',cache:'no-store',redirect:'error',headers:{Accept:'application/json'},signal:ac.signal,referrerPolicy:'no-referrer'});
    if(!res.ok){
      const maps={401:['key','The node does not have a usable price key.'],402:['entitlement','The node has no entitlement for this listing.'],403:['entitlement','The node source does not permit this market.'],404:['not_found',source==='cache'?'No saved history for this listing, currency and interval.':'This node or listing has no price history.'],422:['unsupported','The node rejected this listing or interval.'],429:['limited','The node or provider rate-limited this request.'],503:['unavailable','The node price source is unavailable.']};
      const [code,msg]=maps[res.status]||['service','The node could not load prices.'];const after=res.headers.get('Retry-After');
      throw new MarketError(code,msg,res.status===429||(res.status===503&&after)?retryAt(after):0);
    }
    if(!/^application\/json(?:\s*;|$)/i.test(res.headers.get('content-type')||''))throw invalid('format','This is not a compatible Candel market-data endpoint.');
    const text=await readBoundedText(res,256*1024);let data;
    try{data=JSON.parse(text);}catch{throw invalid('format','The node returned invalid JSON.');}
    return parseNodeHistory(data,i,tf,source);
  }catch(e){if(e instanceof MarketError)throw e;throw invalid(signal?.aborted?'cancelled':timed?'timeout':'network',signal?.aborted?'Request cancelled.':timed?'The Candel node did not respond in time.':'Cannot reach the Candel market-data node.');}
  finally{clearTimeout(timer);signal?.removeEventListener('abort',abort);}
}
