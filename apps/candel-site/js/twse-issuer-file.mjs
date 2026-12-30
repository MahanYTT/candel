/* Candel. AGPL-3.0-or-later. Taiwan government dataset 18419.
 * A local file is never authenticated exchange metadata or an entitlement
 * to prices. Only public issuer codes, names and report/listing dates survive.
 * No request, proxy, API key, contact field, or persistent browser write. */
import {parseQuery,visitRows} from './catalog.mjs';
import {instrument,MarketError} from './market.mjs';
export const TWSE_ISSUER_LINKS=Object.freeze({
  dataset:'https://data.gov.tw/en/datasets/18419',
  csv:'https://mopsfin.twse.com.tw/opendata/t187ap03_L.csv',
  json:'https://openapi.twse.com.tw/v1/opendata/t187ap03_L',
  license:'https://data.gov.tw/en/license'
});
export const TWSE_ISSUER_ATTRIBUTION='Taiwan Stock Exchange Corporation and the Securities and Futures Bureau, Basic Information of Listed Companies (Taiwan Government Open Data Platform, dataset 18419). Open Government Data License v1.0.';
export const FILE_LIMIT=8*1024*1024;
const header=['公司代號','公司名稱','公司簡稱','英文簡稱','出表日期','上市日期'];
const oneDay=86_400_000,sourceName='User-selected TWSE-format issuer file (not authenticated)';
const cmp=(a,b)=>a<b?-1:a>b?1:0;
const normal=s=>s.normalize('NFKD').replace(/\p{M}/gu,'').toLowerCase().replace(/[^\p{L}\p{N}]+/gu,'');
const clean=(s,max=512)=>typeof s==='string'&&s.length<=max&&!/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/u.test(s);
const allowed=s=>clean(s,64)&&s===s.trim()&&/[A-Za-z0-9]/.test(s)&&/^[A-Za-z0-9._^ &@!+/'-]+$/.test(s)&&!s.startsWith('/')&&!s.endsWith('/')&&!s.includes('//');
const fail=s=>{throw new MarketError('format',s);};
const taipeiToday=now=>Math.floor((now+8*60*60_000)/oneDay);
function day(raw,roc){
  if(typeof raw!=='string'||!(roc?/^\d{7}$/:/^\d{8}$/).test(raw))return null;
  const cut=roc?3:4,y=Number(raw.slice(0,cut))+(roc?1911:0),m=Number(raw.slice(cut,cut+2)),d=Number(raw.slice(cut+2));
  if(y<1900||y>9999||m<1||m>12||d<1||d>31)return null;
  const dt=new Date(Date.UTC(y,m-1,d));
  if(dt.getUTCFullYear()!==y||dt.getUTCMonth()!==m-1||dt.getUTCDate()!==d)return null;
  return {iso:dt.toISOString().slice(0,10),day:Math.floor(+dt/oneDay)};
}
function readEncoding(bytes){
  if(!(bytes instanceof Uint8Array)||!bytes.length||bytes.length>FILE_LIMIT)fail('Choose a nonempty official CSV or JSON file up to 8 MiB.');
  try{return new TextDecoder('utf-8',{fatal:true}).decode(bytes);}catch{}
  // Legacy Chinese CSV downloads can use Big5. Never default to it without
  // finding the expected first-party Chinese schema in the decoded header.
  try{
    const s=new TextDecoder('big5',{fatal:true}).decode(bytes),h=s.split(/[\n\r]/,1)[0];
    if(header.every(k=>h.includes(k)))return s;
  }catch{}
  fail('Unrecognized file text encoding. Use the official UTF-8 CSV or JSON download.');
}
export function parseTwseIssuerFile(input,now=Date.now()){
  const source=(typeof input==='string'?input:readEncoding(input));
  if(!source||source.length>FILE_LIMIT||!Number.isFinite(now))fail('Choose a nonempty official CSV or JSON file up to 8 MiB.');
  const raw=source.replace(/^\uFEFF/,'').trimStart(),today=taipeiToday(now),table=new Map();
  let rawRows=0,skipped=0,conflicts=0,duplicates=0;
  function accept(values){
    if(++rawRows>20000)fail('Too many issuer records. The previous index was kept.');
    const [code,name,short,english,reportRaw,listedRaw]=values;
    const report=day(reportRaw,true),listed=day(listedRaw,false);
    if(!allowed(code)||!clean(name)||!name.trim()||!clean(short)||!clean(english)||!report||!listed||listed.day>report.day||report.day>today){skipped++;return;}
    const r={code,name,short,english,report:report.iso,listed:listed.iso,day:report.day,keys:[normal(name),normal(short),normal(english)]};
    const key=code.toUpperCase();
    if(table.has(key)){
      const old=table.get(key);if(!old)return;
      if(old.code===code&&old.name===name&&old.short===short&&old.english===english&&old.report===report.iso&&old.listed===listed.iso)duplicates++;
      else{table.set(key,null);conflicts++;}
    }else table.set(key,r);
  }
  if(raw.startsWith('[')){
    let entries;try{entries=JSON.parse(raw);}catch{fail('The selected JSON file is not valid.');}
    if(!Array.isArray(entries)||!entries.length||entries.length>20000)fail('Unexpected TWSE issuer registry size.');
    if(!entries.some(x=>x&&typeof x==='object'&&Object.hasOwn(x,header[0])&&Object.hasOwn(x,header[4])))fail('This is not the TWSE listed-company registry (dataset 18419).');
    for(const obj of entries){if(!obj||typeof obj!=='object'||Array.isArray(obj)){skipped++;rawRows++;continue;}
      accept(header.map((k,i)=>obj[k]??(i===2||i===3?'':null)));
    }
  }else{
    let idx=null,width=0;
    visitRows(raw,',',20001,row=>{
      if(!idx){width=row.length;idx=header.map(k=>row.indexOf(k));if(new Set(row).size!==row.length||idx.some(i=>i<0))fail('This CSV is not the official listed-company schema (dataset 18419).');return;}
      if(row.length!==width)fail('A TWSE data row has the wrong number of columns. The previous index was kept.');
      accept(idx.map(i=>row[i]));
    });
  }
  const rows=[...table.values()].filter(Boolean).sort((a,b)=>cmp(a.code.toUpperCase(),b.code.toUpperCase()));
  if(!rows.length)fail('No uniquely identified issuer with a valid source report date. The previous index was kept.');
  let oldest=rows[0],newest=rows[0];for(const row of rows){if(oldest.day>row.day)oldest=row;if(newest.day<row.day)newest=row;}
  return {rows,summary:{total:rows.length,rawRows,skipped,conflicts,duplicates,reportDate:oldest.report===newest.report?oldest.report:null,
    reportRange:[oldest.report,newest.report],stale:today-oldest.day>7,historical:today-oldest.day>31,importedAt:now,retrievedAt:null,verified:false,
    attribution:TWSE_ISSUER_ATTRIBUTION,datasetUrl:TWSE_ISSUER_LINKS.dataset,licenseUrl:TWSE_ISSUER_LINKS.license}};
}
function item(r){
  const i=instrument('reference',r.code,r.name,'TWSE','XTAI','Taiwan','','Listed issuer');
  if(!i)fail('A source identifier cannot be represented safely.');
  i.referenceName=sourceName+(r.english?' | '+r.english:'');i.referenceDate=r.report;
  i.referenceProvider='user_file';i.sourceVerified=false;i.listedDate=r.listed;
  return i;
}
export class LocalTwseDirectory{
  #registry=null;#last=null;
  import(bytes,now=Date.now()){const next=parseTwseIssuerFile(bytes,now);this.#registry=next;this.#last=null;return next.summary;}
  page(raw='',kind='all',page=0,pageSize=30,now=Date.now()){
    const doc=this.#registry;if(!doc)fail('Choose a TWSE listed-company CSV or JSON file first.');
    if(typeof raw!=='string'||raw.length>256||!['all','stocks','etfs'].includes(kind))fail('Invalid local directory search.');
    const size=Math.max(1,Math.min(100,Number.isFinite(pageSize)?Math.trunc(pageSize):30));
    const key=JSON.stringify([raw,kind]);let match=this.#last?.key===key?this.#last.match:null;
    if(!match){
      let ranked=[];
      if(kind==='all'){
        const q=raw.trim()?parseQuery(raw):null;
        if(!q||!q.venue||['TWSE','XTAI'].includes(q.venue)){
          for(const row of doc.rows){
            let score=-1;
            if(!q||row.code.toUpperCase()===q.upper)score=0;
            else if(!q.venue){
              if(row.keys.includes(q.folded))score=1;
              else if(row.code.toUpperCase().startsWith(q.upper))score=2;
              else if(row.keys.some(k=>k.startsWith(q.folded)))score=3;
              else if(q.folded.length>=2&&row.keys.some(k=>k.includes(q.folded)))score=4;
            }
            if(score>=0)ranked.push([score,row]);
          }
        }
      }
      ranked.sort((a,b)=>a[0]-b[0]||cmp(a[1].code.toUpperCase(),b[1].code.toUpperCase()));
      match=ranked.map(p=>p[1]);this.#last={key,match};
    }
    const p=Math.max(0,Math.min(Number.isFinite(page)?Math.trunc(page):0,Math.max(0,Math.ceil(match.length/size)-1)));
    const today=taipeiToday(now),oldest=Math.floor(Date.parse(doc.summary.reportRange[0]+'T00:00:00Z')/oneDay);
    const stale=today-oldest>7||now<doc.summary.importedAt;
    let warning='User-selected file: source and download date are unverified. Trading currency and security class are not supplied.';
    if(kind!=='all')warning+=' Choose All to inspect listed issuers without assuming stock or ETF status.';
    if(stale)warning+=' These are dated source records, not current listing or trading status.';
    if(doc.summary.skipped||doc.summary.conflicts)warning+=' '+doc.summary.skipped+' unusable row(s) and '+doc.summary.conflicts+' conflicting company code(s) were withheld.';
    return {items:match.slice(p*size,(p+1)*size).map(item),total:match.length,page:p,pageSize:size,warning,reportDate:doc.summary.reportDate,stale};
  }
}