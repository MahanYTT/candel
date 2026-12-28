/* Candel. AGPL-3.0-or-later. Read-only local-node observations, never a source fallback. */
import {MarketError, dateUtc, instrument, readBoundedText, retryAt, notFuture} from './market.mjs';
import {decimal} from './decimal.mjs';

const err=(code,message,after=0)=>new MarketError(code,message,after);
const fail=(s)=>{throw err('format',s);};
const whole=(v,min=0)=>Number.isSafeInteger(v)&&v>=min;
const str=(v,max=512)=>typeof v==='string'&&v.length<=max&&!/[\x00-\x1f\x7f]/.test(v);
const object=(x)=>x!==null&&typeof x==='object'&&!Array.isArray(x);
const kindSet=new Set(['all','stocks','etfs']);
const sourceStates=new Set(['fresh','stale','unavailable','imported']);
const optionalText=(v,n)=>v==null||str(v,n);
const snapshotPattern=/^[0-9a-f]{64}$/;
export function twseEligible(i) {
  return ['twelve','twse'].includes(i?.provider)&&i.exchange==='TWSE'&&i.mic==='XTAI'&&i.currency==='TWD'
    &&['Common Stock','ETF'].includes(i.type)&&/^\d{4,6}$/.test(i.symbol);
}

export function parseOfficialClose(raw,listing,now=Date.now()) {
  if(!twseEligible(listing)||!object(raw)||raw.schema_version!==1||raw.provider!=='TWSE'
    ||raw.source!=='official_session_close'||raw.is_intraday!==false||raw.timezone!=='Asia/Taipei')fail('The node did not return a verified Taiwan exchange session close.');
  const id=raw.listing;
  if(!object(id)||id.symbol!==listing.symbol||id.exchange!==listing.exchange||id.mic_code!==listing.mic
    ||id.currency!==listing.currency||id.instrument_type!==listing.type)fail('The exchange close belongs to a different listing, venue or currency.');
  let date;try{date=dateUtc(raw.session_date,true);}catch{fail('The exchange returned an invalid session date.');}
  const wall=raw.received_at_ms,ref=raw.reference_checked_at_ms;
  if(!/^\d{4}-\d\d-\d\d$/.test(raw.session_date)||!Number.isFinite(date)||!notFuture(date,true,now,'Asia/Taipei')
    ||!whole(wall,1)||!whole(ref,1)||wall>now+5*60e3||ref>now+5*60e3
    ||!notFuture(date,true,wall,'Asia/Taipei'))fail('The exchange observation or retrieval time does not match.');
  // Parse and retain the actual precision; a rounded display or a missing value is not a close.
  if(typeof raw.close!=='string'||raw.close.length>64||!/^\d+(?:\.\d{1,8})?$/.test(raw.close)||!(decimal(raw.close)?.units>0n))fail('The exchange did not publish a usable closing price.');
  if(!str(raw.attribution,512)||!raw.attribution.trim()||raw.dataset_url!=='https://data.gov.tw/en/datasets/11549'
    ||raw.license_url!=='https://data.gov.tw/en/license')fail('The supplied exchange attribution did not match the dataset.');
  return {close:raw.close,session:raw.session_date,currency:id.currency,received:wall,checked:ref,
    timezone:raw.timezone,attribution:raw.attribution,dataset:raw.dataset_url,license:raw.license_url};
}

function scopeOf(kind,query,page,pageSize,snapshot) {
  if(!kindSet.has(kind)||!str(query,128)||!whole(page)||page>1000000||!whole(pageSize,1)||pageSize>100
    ||(snapshot!=null&&(!str(snapshot,64)||!snapshotPattern.test(snapshot))))throw err('query','Invalid directory page request.');
  return {kind,query:query.trim(),page,pageSize,snapshot};
}

export function parseNodeDirectory(raw,expected,now=Date.now()) {
  if(!object(raw)||raw.schema_version!==1||raw.source!=='node_reference_catalog'||raw.universe_complete!==false
    ||raw.kind!==expected.kind||raw.query!==expected.query||raw.page_size!==expected.pageSize
    ||!whole(raw.total)||raw.total>5_000_000||!whole(raw.page)||raw.page!==Math.min(expected.page,Math.max(0,Math.ceil(raw.total/raw.page_size)-1))
    ||typeof raw.partial!=='boolean'||typeof raw.stale!=='boolean'||!optionalText(raw.warning,1600)
    ||!str(raw.scope,1000)||!Array.isArray(raw.listings)||!Array.isArray(raw.sources)||raw.sources.length<1||raw.sources.length>3
    ||raw.listings.length!==Math.min(raw.page_size,Math.max(0,raw.total-raw.page*raw.page_size)))fail('The node returned an inconsistent directory page.');
  if(raw.snapshot_id!=null&&(!str(raw.snapshot_id,64)||!snapshotPattern.test(raw.snapshot_id)))fail('The node returned invalid directory provenance.');
  if(expected.snapshot&&expected.snapshot!==raw.snapshot_id)throw err('snapshot','The reference directory changed. Reopen page one.');
  const sourceIds=new Set(),sources=raw.sources.map(s=>{
    if(!object(s)||!['stocks','etf','sec'].includes(s.id)||sourceIds.has(s.id)||!str(s.label,200)||!s.label
      ||!sourceStates.has(s.state)||!optionalText(s.warning,1200)
      ||(s.raw_rows!=null&&!whole(s.raw_rows))||(s.identifiable_rows!=null&&!whole(s.identifiable_rows))
      ||(s.retrieved_unix_ms!=null&&(!whole(s.retrieved_unix_ms,1)||s.retrieved_unix_ms>now+5*60e3))
      ||(['fresh','stale'].includes(s.state)&&s.retrieved_unix_ms==null))fail('The node did not identify its reference sources.');
    sourceIds.add(s.id);
    return {id:s.id,label:s.label,state:s.state,received:s.retrieved_unix_ms,raw:s.raw_rows,identified:s.identifiable_rows,warning:s.warning};
  });
  const ids=new Set(),items=raw.listings.map(r=>{
    if(!object(r)||!str(r.symbol,64)||!r.symbol||!str(r.name,512)||!str(r.exchange,128)||!r.exchange
      ||!optionalText(r.mic_code,32)||!optionalText(r.currency,24)||!optionalText(r.instrument_type,100)
      ||!str(r.reference_source,512)||!r.reference_source)fail('The node returned an incomplete listing identity.');
    const provider=r.market_provider;
    if(!['twelve','twse','reference',null].includes(provider))fail('The node did not identify the market source consistently.');
    const knownPriceSource=provider==='twelve'||provider==='twse';
    if(knownPriceSource&&(!r.instrument_type||!r.mic_code||!r.currency))fail('The node assigned a price source without a complete listing identity.');
    const kind=r.instrument_type||'Type not supplied';
    const item=instrument(knownPriceSource?provider:'reference',r.symbol,r.name,r.exchange,r.mic_code??'',r.country??'',r.currency??'',kind);
    if(!item||ids.has(item.id)||item.symbol!==r.symbol||item.exchange!==r.exchange||item.currency!==(r.currency??'')
      ||item.mic!==(r.mic_code??'')||item.type!==kind)fail('The node returned an ambiguous listing identity.');
    ids.add(item.id);return item;
  });
  return {items,page:raw.page,total:raw.total,scope:raw.scope,partial:raw.partial,stale:raw.stale,
    warning:raw.warning,snapshot:raw.snapshot_id??null,sources};
}

async function nodeJson(path,params,origin,signal,fetcher,timeoutMs) {
  if(signal?.aborted)throw err('cancelled','Request cancelled.');
  const url=new URL(path,origin);
  if(url.username||url.password||!(url.protocol==='https:'||(url.protocol==='http:'&&['127.0.0.1','[::1]','localhost'].includes(url.hostname))))throw err('source','Use an HTTPS or loopback Candel node.');
  url.search=new URLSearchParams(params);
  const c=new AbortController();let timed=false;
  const abort=()=>c.abort(),timer=setTimeout(()=>{timed=true;c.abort();},timeoutMs);
  signal?.addEventListener('abort',abort,{once:true});
  try {
    const r=await fetcher(url.href,{method:'GET',mode:'same-origin',credentials:'omit',cache:'no-store',redirect:'error',referrerPolicy:'no-referrer',headers:{Accept:'application/json'},signal:c.signal});
    if(!r.ok){const m={400:['query','The node cannot use that exact request.'],403:['unavailable','The local source refused this request.'],
      404:['not_found','This node has no such observation or compatible endpoint.'],409:['snapshot','The reference directory changed. Reopen page one.'],
      429:['limited','The reference source asked the node to wait.'],502:['source','The reference source returned unusable data.'],
      503:['unavailable','The local node or its reference source is unavailable.']};
      const [code,message]=m[r.status]||['service','The node could not complete this request.'];throw err(code,message,r.headers.get('Retry-After')?retryAt(r.headers.get('Retry-After')):0);}
    if(!/^application\/json(?:\s*;|$)/i.test(r.headers.get('content-type')||''))fail('This is not a compatible Candel node endpoint.');
    let body;try{body=JSON.parse(await readBoundedText(r,256*1024));}catch(e){if(e instanceof MarketError)throw e;fail('The node did not return usable data.');}
    return body;
  }catch(e){if(e instanceof MarketError)throw e;throw err(signal?.aborted?'cancelled':timed?'timeout':'network',signal?.aborted?'Request cancelled.':timed?'The local node did not respond in time.':'Cannot reach the local Candel node.');}
  finally{clearTimeout(timer);signal?.removeEventListener('abort',abort);}
}
export async function nodeDirectory({kind='all',query='',page=0,pageSize=30,snapshot=null},origin,signal,fetcher=globalThis.fetch) {
  const e=scopeOf(kind,query,page,pageSize,snapshot);
  const params={kind:e.kind,q:e.query,page:String(e.page),page_size:String(e.pageSize)};
  if(e.snapshot)params.snapshot_id=e.snapshot;
  return parseNodeDirectory(await nodeJson('/api/v1/market/listings',params,origin,signal,fetcher,page?15000:60000),e);
}
export async function nodeOfficialClose(i,origin,signal,fetcher=globalThis.fetch) {
  if(!twseEligible(i))throw err('unsupported','The official exchange close is available only for identified TWD listings on TWSE.');
  return parseOfficialClose(await nodeJson('/api/v1/market/close',{provider:'twse',mic:i.mic,ticker:i.symbol,currency:i.currency,type:i.type},origin,signal,fetcher,25000),i);
}
