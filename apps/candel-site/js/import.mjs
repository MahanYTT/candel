/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
import {MarketError,validateBar,sortBars,dateUtc,marketTimeLimit} from './market.mjs';
import {parseRows} from './catalog.mjs';
const bad=m=>new MarketError('csv',m);
export function parseLocal(text,filename='Local CSV'){
  if(typeof text!=='string'||text.length>6_000_000)throw bad('Choose a CSV smaller than 5 MiB.');
  const rows=parseRows(text,',',50001), cols=(rows.shift()||[]).map(x=>x.trim().toLowerCase());
  if(new Set(cols).size!==cols.length)throw bad('CSV column names must be unique.');
  const clocks=['date','datetime','timestamp','timestamp_s','timestamp_ms','timestamp_us','timestamp_ns'];
  const timeCols=clocks.filter(c=>cols.includes(c));
  if(timeCols.length!==1)throw bad('Use one date, timestamp, or explicitly scaled Unix timestamp column.');
  const timeKey=timeCols[0],dateCol=cols.indexOf(timeKey),scales={timestamp_s:1000000000n,timestamp_ms:1000000n,timestamp_us:1000n,timestamp_ns:1n};
  const indices=['open','high','low','close'].map(k=>cols.indexOf(k)),vol=cols.indexOf('volume');
  if(indices.includes(-1))throw bad('Required columns: date (or timestamp), open, high, low, close. Volume is optional.');
  if(!rows.length)throw bad('There are no bars in this file.');
  let dateOnly=null,precise=timeKey==='timestamp_ns'||timeKey==='timestamp_us';
  const nsMin=-9223372036854775808n,nsMax=9223372036854775807n;
  const bars=rows.map((row,index)=>{
    const line=index+2;if(row.length!==cols.length)throw bad('Unexpected number of columns on row '+line+'.');
    const raw=row[dateCol].trim(),factor=scales[timeKey],day=!factor&&/^\d{4}-\d\d-\d\d$/.test(raw);
    if(dateOnly==null)dateOnly=day;else if(day!==dateOnly)throw bad('Do not mix trade dates and intraday timestamps in the same file.');
    let t,ns=null;
    if(factor){
      if(!/^-?\d{1,20}$/.test(raw))throw bad('Invalid explicit Unix timestamp on row '+line+'.');
      ns=BigInt(raw)*factor;
      if(ns<nsMin||ns>nsMax)throw bad('Timestamp exceeds the supported nanosecond range on row '+line+'.');
      t=Number(ns>=0n?ns/1000000n:(ns-999999n)/1000000n);
    }else if(day){t=dateUtc(raw,true);}
    else {
      const match=/^(\d{4}-\d\d-\d\d)T(\d\d:\d\d:\d\d)(?:\.(\d{1,9}))?(Z|[+-]\d\d:\d\d)$/.exec(raw);
      if(!match||!Number.isFinite(dateUtc(match[1]+' '+match[2])))throw bad('Row '+line+' needs a valid ISO date or an intraday timestamp with an explicit UTC offset.');
      const fraction=(match[3]||'').padEnd(9,'0');t=Date.parse(match[1]+'T'+match[2]+'.'+fraction.slice(0,3)+match[4]);
      if(!Number.isSafeInteger(t))throw bad('Invalid UTC timestamp on row '+line+'.');
      ns=BigInt(t)*1000000n+BigInt(fraction.slice(3));if(ns<nsMin||ns>nsMax)throw bad('Timestamp exceeds the supported nanosecond range on row '+line+'.');
      if(ns%1000000n!==0n)precise=true;
    }
    if(!Number.isSafeInteger(t)||t>marketTimeLimit(day)||(ns!==null&&ns>BigInt(marketTimeLimit(false))*1000000n))throw bad('Row '+line+' is outside the permitted observation time. No future prices were imported.');
    try{
      const bar=validateBar(t,...indices.map(i=>row[i]),vol>=0?row[vol]:null);
      if(ns!==null)bar.timestampNs=ns.toString();return bar;
    }catch{throw bad('Invalid date, OHLC or volume on row '+line+'.');}
  });
  if(dateOnly)sortBars(bars);else{
    bars.sort((a,b)=>a.t-b.t||(BigInt(a.timestampNs)<BigInt(b.timestampNs)?-1:BigInt(a.timestampNs)>BigInt(b.timestampNs)?1:0));
    if(bars.some((b,i)=>i>0&&b.timestampNs===bars[i-1].timestampNs))throw bad('The file contains duplicate exact observation times.');
  }
  return {bars,dateOnly,currency:'',source:'Local file: '+filename,timezone:dateOnly?'date as supplied':'UTC',timestampPrecision:precise?'ns':'ms',fetchedAt:Date.now()};
}
export function csvOf(series){
  const cell=n=>n==null?'':String(n),ns=!series.dateOnly&&series.timestampPrecision==='ns';
  return [series.dateOnly?'Date,Open,High,Low,Close,Volume':(ns?'timestamp_ns':'timestamp_ms')+',open,high,low,close,volume',...series.bars.map(b=>[(series.dateOnly?new Date(b.t).toISOString().slice(0,10):ns?b.timestampNs:b.t),...['o','h','l','c','v'].map(k=>b.raw?.[k]??b[k])].map(cell).join(','))].join('\r\n')+'\r\n';
}
export function saveCsv(series,filename,doc=document){
  const url=URL.createObjectURL(new Blob([csvOf(series)],{type:'text/csv;charset=utf-8'})),a=doc.createElement('a');
  a.href=url;a.download=(filename||'candel').replace(/[^\w.-]/g,'_').slice(0,100)+'.csv';a.click();setTimeout(()=>URL.revokeObjectURL(url),2000);
}
