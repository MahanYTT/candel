/* Candel – Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later. */
import {MarketError,validateBar,sortBars,sameEquity,priceable,notFuture} from './market.mjs';
const requestFrames={'1min':'1m','5min':'5m','15min':'15m','30min':'30m','45min':'45m','1h':'1h','2h':'2h','8h':'8h','4h':'4h','1day':'1D','1week':'1W','1month':'1M'};
const eq=(a,b)=>typeof a==='string'&&typeof b==='string'&&a.toUpperCase()===b.toUpperCase();
export function parseNodeHistory(data,i,tf){
  const l=data?.listing;
  if(data?.schema_version!==1 || data.provider!=='Twelve Data'||data.source!=='provider'||!l||!sameEquity({...l,type:l.instrument_type},i)||!eq(data.interval,tf)||!Array.isArray(data.bars))throw new MarketError('identity','The node did not verify this listing, currency and interval. No data was shown.');
  const dateOnly=['1day','1week','1month'].includes(tf);
  if(data.timestamp_kind!==(dateOnly?'session_date':'bar_open'))throw new MarketError('format','Unknown timestamp convention from the node.');
  const bars=sortBars(data.bars.map(b=>validateBar(notFuture(b?.timestamp_ms,dateOnly),b?.open,b?.high,b?.low,b?.close,b?.volume)));
  if(data.as_of_ms!==bars.at(-1).t)throw new MarketError('format','The source time does not match the final bar.');
  return {bars,dateOnly,currency:l.currency,source:'Twelve Data via this Candel node',timezone:dateOnly?(data.exchange_timezone||'exchange calendar'):'UTC',fetchedAt:Date.now()};
}
export async function nodeHistory(i,tf,origin,signal,fetcher=globalThis.fetch){
  if(!priceable(i))throw new MarketError('identity','Missing verified stock or ETF identity, MIC or currency.');
  if(!requestFrames[tf])throw new MarketError('interval','This interval is unavailable from the node.');
  const url=new URL('/api/v1/market/history',origin);
  url.search=new URLSearchParams({exchange:i.mic||i.exchange,ticker:i.symbol,tf:requestFrames[tf],limit:'240',...(i.currency?{currency:i.currency}:{})});
  const ac=new AbortController(),abort=()=>ac.abort(),timer=setTimeout(abort,16000);if(signal?.aborted)abort();signal?.addEventListener('abort',abort,{once:true});
  try{const res=await fetcher(url.href,{method:'GET',mode:'same-origin',credentials:'omit',cache:'no-store',redirect:'error',headers:{Accept:'application/json'},signal:ac.signal});
    if(!res.ok){
      const maps={401:['key','The node does not have a usable price key.'],402:['entitlement','The node has no entitlement for this listing.'],403:['entitlement','The node’s source does not permit this market.'],404:['not_found','This node or listing has no price history.'],422:['unsupported','The node rejected this listing or interval.'],429:['limited','The node or provider rate-limited this request.'],503:['unavailable','The node’s price source is unavailable.']};
      const [code,msg]=maps[res.status]||['service','The node could not load prices.'];throw new MarketError(code,msg);
    }
    if(!res.headers.get('content-type')?.includes('application/json'))throw new MarketError('format','This is not a compatible Candel market-data endpoint.');
    const data=await res.json();return parseNodeHistory(data,i,tf);
  }catch(e){if(e instanceof MarketError)throw e;throw new MarketError(signal?.aborted?'cancelled':'network',signal?.aborted?'Request cancelled.':'Cannot reach the Candel market-data node.');}
  finally{clearTimeout(timer);signal?.removeEventListener('abort',abort);}
}
