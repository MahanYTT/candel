/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
import {MarketError,validateBar,sortBars,dateUtc,marketTimeLimit} from './market.mjs';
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
export function saveCsv(series,filename,doc=document){
  const url=URL.createObjectURL(new Blob([csvOf(series)],{type:'text/csv;charset=utf-8'})),a=doc.createElement('a');
  a.href=url;a.download=(filename||'candel').replace(/[^\w.-]/g,'_').slice(0,100)+'.csv';a.click();setTimeout(()=>URL.revokeObjectURL(url),2000);
}
