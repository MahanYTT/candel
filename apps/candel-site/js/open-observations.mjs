/* Candel. A redistributable, dated selection of official Taiwanese exchange sessions.
 * Data credits and usage terms live next to each observation and in the attributed artifact. */
import {MarketError,instrument,validateBar,dateUtc,notFuture,readBoundedText} from './market.mjs';
import {decimal} from './decimal.mjs';
const DATASET='https://data.gov.tw/en/datasets/11549',LICENSE='https://data.gov.tw/en/license';
const REGISTRY='https://data.gov.tw/en/datasets/18419';
const FIGI='https://www.openfigi.com/api/documentation',FIGI_USE='https://www.openfigi.com/about/benefits';
const invalid=msg=>{throw new MarketError('integrity',msg);};
const text=(x,max=512)=>typeof x==='string'&&x.length>0&&x.length<=max&&!/[\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]/.test(x);
const clock=(s,now)=>{if(!text(s,64)||!/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,9})?(?:Z|\+00:00)$/.test(s))invalid('An open-data source timestamp was not supplied.');
  const t=Date.parse(s);if(!Number.isFinite(t)||t<=0||t>now+5*60e3)invalid('Invalid open-data source retrieval clock.');return t;};
const integer=v=>v==null||typeof v==='string'&&/^\d{1,24}$/.test(v);
const officialEditions=new Set(['https://openapi.twse.com.tw/v1/exchangeReport/STOCK_DAY_ALL','https://www.twse.com.tw/exchangeReport/STOCK_DAY_ALL?response=open_data']);
export function parseOpenReport(d,now=Date.now()){
  if(!d||d.schema_version!==1||d.source!=='twse_open_data'||d.dataset_url!==DATASET||d.license_url!==LICENSE||
    d.issuer_dataset_url!==REGISTRY||d.issuer_resource_url!=='https://mopsfin.twse.com.tw/opendata/t187ap03_L.csv'||d.reference_url!==FIGI||d.reference_use_url!==FIGI_USE||!text(d.attribution,1200)||!text(d.reference_attribution,1200)||
    !Array.isArray(d.listings)||!d.listings.length||d.listings.length>20)invalid('The public observation file is incomplete or unattributed.');
  const built=clock(d.generated_at,now),ids=new Set(),out=[];
  for(const l of d.listings){
    if(!l||!/^\d{4,6}$/.test(l.symbol)||ids.has(l.symbol)||l.exchange!=='TWSE'||l.mic_code!=='XTAI'||l.instrument_type!=='Common Stock'||
      l.currency!=='TWD'||!text(l.name)||!/^BBG[A-Z0-9]{9}$/.test(l.venue_figi)||!Array.isArray(l.sessions)||!l.sessions.length||l.sessions.length>1200)invalid('A public listing could not be tied to the exact venue, class and unit.');
    ids.add(l.symbol);const checked=clock(l.reference_checked_at,now),issuerChecked=clock(l.issuer_checked_at,now),issued=dateUtc(l.issuer_report_date,true),sessions=[];if(checked>built||issuerChecked>built||!Number.isFinite(issued)||!notFuture(issued,true,issuerChecked,'Asia/Taipei'))invalid('The public issuer observation has an inconsistent source clock.');let prior=-Infinity;
    for(const s of l.sessions){const t=dateUtc(s?.date,true),received=clock(s?.retrieved_at,now),c=decimal(s?.close);
      if(!Number.isFinite(t)||t<=prior||!notFuture(t,true,received,'Asia/Taipei')||s.dataset_url!==DATASET||!officialEditions.has(s.resource_url)||received>built||!c||c.units<=0n||
        typeof s.close!=='string'||!integer(s.volume)||!integer(s.transactions)||s.volume_unit!=='shares')invalid('The dated open-data observations are inconsistent.');
      const missing=['open','high','low'].some(k=>s[k]==null);
      if(['open','high','low'].some(k=>s[k]!=null&&(typeof s[k]!=='string'||!decimal(s[k])||decimal(s[k]).units<=0n)))invalid('Invalid published source price.');
      let bar=null;
      if(!missing){if(['open','high','low'].some(k=>typeof s[k]!=='string'))invalid('Open-data candles require the source numeric strings.');bar=validateBar(t,s.open,s.high,s.low,s.close,s.volume);}
      sessions.push({date:s.date,t,close:s.close,bar,transactions:s.transactions,volume:s.volume,received,endpoint:s.resource_url});prior=t;
    }
    const item=instrument('open_twse',l.symbol,[l.short_name_en,l.name].filter(v=>text(v)).join(' · '),l.exchange,l.mic_code,'Taiwan',l.currency,l.instrument_type);
    if(!item)invalid('The public listing is unusable.');
    out.push({item,sessions,venueFigi:l.venue_figi,referenceTime:checked});
  }
  return {listings:out,generated:built,dataset:DATASET,license:LICENSE,issuerDataset:REGISTRY,reference:FIGI,referenceUse:FIGI_USE,
    attribution:d.attribution,referenceAttribution:d.reference_attribution};
}
export function chartFromOpen(report,symbol){
 const l=report.listings.find(x=>x.item.symbol===symbol);
 if(!l)invalid('No open-data sessions are included for that exact listing.');
 const last=l.sessions.at(-1),bars=l.sessions.map(s=>s.bar).filter(Boolean);
 if(!last.bar)return {item:l.item,record:l,last,series:null};
 const omitted=l.sessions.length-bars.length;
 return {item:l.item,record:l,last,series:{bars,dateOnly:true,source:'Taiwan Stock Exchange · dated open-data archive'+(omitted?' · '+omitted+' session(s) omitted from the chart because OHLC was incomplete':''),
  currency:l.item.currency,fetchedAt:last.received,observationMode:'published',sourceReport:report,provider:'twse_open_data'}};
}
export async function fetchOpenReport(origin,signal,fetcher=globalThis.fetch){
 const url=new URL('/open-data/twse-observations.json',origin),c=new AbortController(),abort=()=>c.abort(),timer=setTimeout(abort,9000);
 if(signal?.aborted){clearTimeout(timer);throw new MarketError('cancelled','Request cancelled.');}
 signal?.addEventListener('abort',abort,{once:true});
 try{const res=await fetcher(url.href,{headers:{Accept:'application/json'},method:'GET',mode:'same-origin',credentials:'omit',cache:'no-cache',redirect:'error',referrerPolicy:'no-referrer',signal:c.signal});
   if(!res.ok||!/^application\/json(?:\s*;|$)/i.test(res.headers.get('content-type')||''))throw new MarketError('unavailable','The published open-data snapshot is not available on this site.');
   return parseOpenReport(JSON.parse(await readBoundedText(res,900000)));
 }catch(e){if(e instanceof MarketError)throw e;throw new MarketError(signal?.aborted?'cancelled':'unavailable',signal?.aborted?'Request cancelled.':'Cannot read the published snapshot. You can still open a local file.');}
 finally{clearTimeout(timer);signal?.removeEventListener('abort',abort);}
}
