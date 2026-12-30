/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
import {MarketError,validateBar,sortBars,dateUtc,marketTimeLimit,canFrame,priceable} from './market.mjs';
import {visitRows} from './catalog.mjs';
import {createLocalWorker} from './local-worker-entry.mjs';
const bad=m=>new MarketError('csv',m);
const MAX_BYTES=5*1024*1024,MAX_ROWS=50000;
const SCALE={timestamp_s:1000000000n,timestamp_ms:1000000n,timestamp_us:1000n,timestamp_ns:1n};
const CLOCKS=['date','datetime','timestamp',...Object.keys(SCALE)];
const NS_MIN=-(1n<<63n),NS_MAX=(1n<<63n)-1n,NS_PER_MS=1000000n;
function columns(row){
  const cols=row.map(x=>x.trim().toLowerCase());
  if(new Set(cols).size!==cols.length)throw bad('CSV column names must be unique.');
  const times=CLOCKS.filter(c=>cols.includes(c));
  if(times.length!==1)throw bad('Use one date, timestamp, or explicitly scaled Unix timestamp column.');
  const key=times[0],ohlc=['open','high','low','close'].map(k=>cols.indexOf(k));
  if(ohlc.includes(-1))throw bad('Required columns: date (or timestamp), open, high, low, close. Volume is optional.');
  return {length:cols.length,key,time:cols.indexOf(key),ohlc,volume:cols.indexOf('volume')};
}
function readClock(raw,key,line){
  const factor=SCALE[key];let ns,t,precise=false;
  if(factor){
    if(!/^[+-]?\d{1,20}$/.test(raw))throw bad('Invalid explicit Unix timestamp on row '+line+'.');
    ns=BigInt(raw)*factor;precise=key==='timestamp_us'||key==='timestamp_ns';
  }else if(/^\d{4}-\d\d-\d\d$/.test(raw)){
    t=dateUtc(raw,true);
    if(!Number.isSafeInteger(t))throw bad('Invalid calendar date on row '+line+'.');
    return {t,ns:null,precise:false};
  }else{
    if(key==='date')throw bad('Row '+line+' needs a YYYY-MM-DD calendar date for Date. For intraday data, name the column timestamp or datetime.');
    const match=/^(\d{4}-\d\d-\d\d)T(\d\d:\d\d:\d\d)(?:\.(\d{1,9}))?(Z|[+-]\d\d:\d\d)$/.exec(raw);
    if(!match||!Number.isFinite(dateUtc(match[1]+' '+match[2])))throw bad('Row '+line+' needs a valid ISO date or an intraday timestamp with an explicit UTC offset.');
    const fraction=(match[3]||'').padEnd(9,'0');
    // Date parses exactly three digits here. Keep the remaining six separately, including before 1970.
    t=Date.parse(match[1]+'T'+match[2]+'.'+fraction.slice(0,3)+match[4]);
    if(!Number.isSafeInteger(t))throw bad('Invalid UTC timestamp on row '+line+'.');
    ns=BigInt(t)*NS_PER_MS+BigInt(fraction.slice(3));precise=(match[3]?.length||0)>3;
  }
  if(ns<NS_MIN||ns>NS_MAX)throw bad('Timestamp exceeds the supported nanosecond range on row '+line+'.');
  // BigInt division truncates toward zero, but -1 ns belongs to millisecond -1.
  return {t:Number(ns>=0n?ns/NS_PER_MS:(ns-NS_PER_MS+1n)/NS_PER_MS),ns,precise};
}
export function parseLocal(text,filename='Local CSV'){
  if(typeof text!=='string'||text.length>MAX_BYTES||
     (text.length>MAX_BYTES/3&&/[^\x00-\x7f]/.test(text)&&new TextEncoder().encode(text).byteLength>MAX_BYTES))
    throw bad('Choose a CSV no larger than 5 MiB.');
  const now=Date.now(),dateCap=marketTimeLimit(true,now),instantCap=BigInt(marketTimeLimit(false,now))*NS_PER_MS;
  let header,dateOnly=null,precise=false;const bars=[];
  // Visit source rows once. Do not retain both a second 50,000-row matrix of text fields and the finished bars.
  visitRows(text,',',MAX_ROWS+1,row=>{
    if(!header){header=columns(row);return;}
    const line=bars.length+2;
    if(row.length!==header.length)throw bad('Unexpected number of columns on row '+line+'.');
    const {t,ns,precise:subms}=readClock(row[header.time].trim(),header.key,line),day=ns===null;
    if(dateOnly==null)dateOnly=day;else if(day!==dateOnly)throw bad('Do not mix trade dates and intraday timestamps in the same file.');
    if(day?t>dateCap:ns>instantCap)throw bad('Row '+line+' is too far in the future. No rows were imported.');
    try{
      const volume=header.volume>=0?row[header.volume].trim():null;
      const bar=validateBar(t,...header.ohlc.map(i=>row[i]),volume);
      if(!day)bar.timestampNs=ns.toString();precise||=subms;bars.push(bar);
    }catch{throw bad('Invalid date, OHLC or volume on row '+line+'.');}
  });
  if(!bars.length)throw bad('There are no bars in this file.');
  if(dateOnly)sortBars(bars);else{
    bars.sort((a,b)=>a.t-b.t||(BigInt(a.timestampNs)<BigInt(b.timestampNs)?-1:BigInt(a.timestampNs)>BigInt(b.timestampNs)?1:0));
    if(bars.some((b,i)=>i>0&&b.timestampNs===bars[i-1].timestampNs))throw bad('The file contains duplicate exact observation times.');
  }
  return {bars,dateOnly,currency:'',source:'Local file: '+filename,timezone:dateOnly?'date as supplied':'UTC',timestampPrecision:precise?'ns':'ms',fetchedAt:now};
}
// Small files stay inexpensive. For larger sources, keep parsing, sorting and validation
// off the rendering thread; the visible series changes only after every batch arrives.
export async function readLocalFile(file,signal){
  const cancel=()=>new MarketError('cancelled','Local import cancelled.');
  if(signal?.aborted)throw cancel();
  if(!file?.size||file.size>MAX_BYTES)throw bad('Choose a nonempty CSV no larger than 5 MiB.');
  if(file.size<128*1024||typeof Worker!=='function'){
    const text=await file.text();if(signal?.aborted)throw cancel();
    return parseLocal(text,file.name);
  }
  let worker;
  try{worker=createLocalWorker('price');}
  catch{throw bad('The local CSV worker is unavailable. Reopen online or use the native app for this file.');}
  const job=await new Promise((resolve,reject)=>{
    let array=null,meta=null,count=0,finished=false;
    const finish=(err,result)=>{
      if(finished)return;finished=true;clearTimeout(timer);signal?.removeEventListener('abort',abort);
      worker.terminate();if(err)reject(err);else resolve(result);
    };
    const abort=()=>finish(cancel()),timer=setTimeout(()=>finish(bad('The local CSV reader timed out. Try opening the file again.')),60000);
    signal?.addEventListener('abort',abort,{once:true});
    worker.onerror=()=>finish(bad('The local CSV worker stopped. Reopen the file or use the native app.'));
    worker.onmessageerror=()=>finish(bad('The browser could not read this local price file.'));
    worker.onmessage=({data})=>{
      try{
        if(data?.type==='error')throw bad(data.message||'Cannot open the local CSV.');
        if(data?.type==='meta'&&array===null&&Number.isInteger(data.total)&&data.total>0&&data.total<=MAX_ROWS){
          meta=data.meta;array=new Array(data.total);
        }else if(data?.type==='rows'&&array&&Array.isArray(data.rows)&&data.rows.length>0&&data.rows.length<=1024&&count+data.rows.length<=array.length){
          for(const [t,ns,o,h,l,c,v] of data.rows){
            const bar={t,o:Number(o),h:Number(h),l:Number(l),c:Number(c),v:v===null?null:Number(v),raw:{o,h,l,c,v}};
            if(ns!==null)bar.timestampNs=ns;array[count++]=bar;
          }
        }else if(data?.type==='done'&&array&&count===array.length){
          finish(null,{...meta,bars:array});return;
        }else throw bad('The local CSV transfer was incomplete.');
        worker.postMessage({type:'next'});
      }catch(e){finish(e);}
    };
    try{if(signal?.aborted){abort();return;}worker.postMessage({type:'read',file});}catch{finish(bad('The browser could not pass this file to its local reader.'));}
  });
  return job;
}
export function csvOf(series){
  const cell=n=>n==null?'':String(n),ns=!series.dateOnly&&series.timestampPrecision==='ns';
  return [series.dateOnly?'Date,Open,High,Low,Close,Volume':(ns?'timestamp_ns':'timestamp_ms')+',open,high,low,close,volume',...series.bars.map(b=>[(series.dateOnly?new Date(b.t).toISOString().slice(0,10):ns?b.timestampNs:b.t),...['o','h','l','c','v'].map(k=>b.raw?.[k]??b[k])].map(cell).join(','))].join('\r\n')+'\r\n';
}
const iso=ms=>Number.isSafeInteger(ms)&&Math.abs(ms)<=8640000000000000?new Date(ms).toISOString():null;
// Describe exactly the current numeric export. Whitelist all fields: local filenames, keys,
// account IDs, internal node hostnames, raw requests, and other privately selected files never enter a note.
export async function observationNote(series,listing,frame,{replay=false}={},webcrypto=globalThis.crypto){
  const n=series?.bars?.length;if(!Number.isInteger(n)||n<1||n>MAX_ROWS||!webcrypto?.subtle)throw bad('A source note needs loaded observations and a secure browser context.');
  const source=listing?.provider;
  const local=source==='csv',published=source==='open_twse',td=source==='twelve',cb=source==='coinbase';
  if(!local&&!published&&!td&&!cb)throw bad('This observed source cannot be identified.');
  if(!local&&(!series.currency||listing.currency!==series.currency))throw bad('Cannot match the observed unit to its source.');
  const provenance={provider:local?'user_local_csv':published?'twse_open_data':td?'twelve_data':'coinbase_spot',
    ticker:local?null:listing.symbol,venue:local?null:(listing.mic||listing.exchange),currency:local?null:series.currency,
    provider_interval:local?null:published?'published_daily_sessions':frame,source_url:null,attribution:null};
  if(local){
    if(series.currency||!series.source.startsWith('Local file: '))throw bad('Cannot match the local file source.');
    provenance.identity_verified=false;provenance.opened_on_device_at_utc=iso(series.fetchedAt);
  }else if(published){
    const report=series.sourceReport,found=report?.listings?.find(v=>v.item.id===listing.id);
    if(series.provider!=='twse_open_data'||series.observationMode!=='published'||!found)throw bad('No verified archive identity for the selected bars.');
    const m=new Map(found.sessions.filter(x=>x.bar).map(x=>[x.t,x]));
    provenance.attribution=report.attribution;provenance.source_url=report.dataset;provenance.license_url=report.license;
    provenance.venue_figi=found.venueFigi;provenance.identity_source_url=report.reference;provenance.identity_terms_url=report.referenceUse;
    provenance.issuer_source_url=report.issuerDataset;
    provenance.included_source_reports=series.bars.map(b=>{
      const s=m.get(b.t);if(!s||s.bar!==b)throw bad('An exported row does not match the attributed source edition.');
      return {session_date:s.date,retrieved_at_utc:iso(s.received),source_url:s.endpoint};
    });
  }else{
    if(series.verifiedListingId!==listing.id||series.sourceInterval!==frame||!canFrame(listing,frame)||(td?!priceable(listing)||!['Twelve Data','Twelve Data via this Candel node','Saved Twelve Data history on this Candel node'].includes(series.source):series.source!=='Coinbase Exchange'))
      throw bad('Cannot match this source or interval to the observed bars.');
    provenance.source_url=td?'https://api.twelvedata.com/time_series':'https://api.exchange.coinbase.com/products/'+encodeURIComponent(listing.symbol)+'/candles';
    if(cb)provenance.terms_url='https://www.coinbase.com/legal/market_data';
    else provenance.attribution_url='https://twelvedata.com/';
    provenance.attribution=td?'Data provided by Twelve Data.':'Coinbase Exchange historical spot candles.';
    provenance.received_by_desk_at_utc=iso(series.fetchedAt);provenance.saved_node_snapshot=series.observationMode==='cache';
    if(provenance.saved_node_snapshot)provenance.snapshot_saved_at_utc=iso(series.savedAt);
  }
  const column=series.dateOnly?'Date':series.timestampPrecision==='ns'?'timestamp_ns':'timestamp_ms';
  const time=b=>series.dateOnly?new Date(b.t).toISOString().slice(0,10):column==='timestamp_ns'?b.timestampNs:String(b.t);
  const bytes=new TextEncoder().encode(csvOf(series)),digest=new Uint8Array(await webcrypto.subtle.digest('SHA-256',bytes));
  return {format:'candel.browser.observations.v1',csv_sha256:[...digest].map(x=>x.toString(16).padStart(2,'0')).join(''),
    csv_bytes:bytes.byteLength,observations:n,missing_volume:series.bars.reduce((sum,b)=>sum+(b.v==null?1:0),0),
    time_basis:series.dateOnly?(local?'supplied_calendar_date':'exchange_session_date'):'utc_instant',time_column:column,
    first_time:time(series.bars[0]),last_time:time(series.bars[n-1]),historical_replay:replay===true,
    scope:replay?'through_replay_cursor':'all_loaded_observations',live_quote:false,provenance,
    note:'The checksum identifies the accompanying numeric CSV, not its authenticity, a live quote, or permission to redistribute provider data.'};
}
function saveText(text,filename,extension,mime,doc){
  const url=URL.createObjectURL(new Blob([text],{type:mime})),a=doc.createElement('a');
  a.href=url;a.download=(filename||'candel').replace(/[^\w.-]/g,'_').slice(0,100)+extension;
  a.click();setTimeout(()=>URL.revokeObjectURL(url),2000);
}
export function saveCsv(series,filename,doc=document){saveText(csvOf(series),filename,'.csv','text/csv;charset=utf-8',doc);}
export function saveSourceNote(note,filename,doc=document){saveText(JSON.stringify(note,null,2)+'\n',filename,'.source.json','application/json',doc);}
