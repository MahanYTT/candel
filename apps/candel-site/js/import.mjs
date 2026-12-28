/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
import {MarketError,validateBar,sortBars,dateUtc,marketTimeLimit} from './market.mjs';
import {parseRows} from './catalog.mjs';
const bad=m=>new MarketError('csv',m);
export function parseLocal(text,filename='Local CSV'){
  if(typeof text!=='string'||text.length>6_000_000)throw bad('Choose a CSV smaller than 5 MiB.');
  const rows=parseRows(text,',',50001), cols=(rows.shift()||[]).map(x=>x.trim().toLowerCase());
  if(new Set(cols).size!==cols.length)throw bad('CSV column names must be unique.');
  const timeCols=['date','datetime','timestamp','timestamp_ms'].filter(c=>cols.includes(c));
  if(timeCols.length!==1)throw bad('Use one date, timestamp, datetime or timestamp_ms column.');const dateCol=cols.indexOf(timeCols[0]),millis=timeCols[0]==='timestamp_ms';
  const indices=['open','high','low','close'].map(k=>cols.indexOf(k)),vol=cols.indexOf('volume');
  if(dateCol<0||indices.includes(-1))throw bad('Required columns: date (or timestamp), open, high, low, close. Volume is optional.');
  if(!rows.length)throw bad('There are no bars in this file.');
  let dateOnly=null;
  const bars=rows.map((row,index)=>{
    const line=index+2;if(row.length!==cols.length)throw bad('Unexpected number of columns on row '+line+'.');
    const raw=row[dateCol].trim(),day=!millis&&/^\d{4}-\d\d-\d\d$/.test(raw);
    if(dateOnly==null)dateOnly=day;else if(day!==dateOnly)throw bad('Do not mix trade dates and intraday timestamps in the same file.');
    let t;
    if(millis){if(!/^-?\d{1,15}$/.test(raw)||!Number.isSafeInteger(Number(raw)))throw bad('Row '+line+' needs a valid Unix timestamp in milliseconds.');t=Number(raw);}
    else if(day)t=dateUtc(raw,true);
    else {
      const match=/^(\d{4}-\d\d-\d\d)T(\d\d:\d\d:\d\d)(?:\.(\d{1,3}))?(Z|[+-]\d\d:\d\d)$/.exec(raw);
      if(!match||!Number.isFinite(dateUtc(match[1]+' '+match[2])))throw bad('Row '+line+' needs a valid ISO date or an intraday timestamp with an explicit UTC offset.');
      t=Date.parse(raw);
    }
    if(!Number.isSafeInteger(t)||t>marketTimeLimit(day))throw bad('Row '+line+' is outside the permitted observation time. No future prices were imported.');
    try{return validateBar(t,...indices.map(i=>row[i]),vol>=0?row[vol]:null);}catch{throw bad('Invalid date, OHLC or volume on row '+line+'.');}
  });
  return {bars:sortBars(bars),dateOnly,currency:'',source:'Local file: '+filename,timezone:dateOnly?'date as supplied':'UTC',fetchedAt:Date.now()};
}
export function csvOf(series){
  const cell=n=>n==null?'':String(n);
  return [series.dateOnly?'Date,Open,High,Low,Close,Volume':'timestamp_ms,open,high,low,close,volume',...series.bars.map(b=>[(series.dateOnly?new Date(b.t).toISOString().slice(0,10):b.t),...['o','h','l','c','v'].map(k=>b.raw?.[k]??b[k])].map(cell).join(','))].join('\r\n')+'\r\n';
}
export function saveCsv(series,filename,doc=document){
  const url=URL.createObjectURL(new Blob([csvOf(series)],{type:'text/csv;charset=utf-8'})),a=doc.createElement('a');
  a.href=url;a.download=(filename||'candel').replace(/[^\w.-]/g,'_').slice(0,100)+'.csv';a.click();setTimeout(()=>URL.revokeObjectURL(url),2000);
}
