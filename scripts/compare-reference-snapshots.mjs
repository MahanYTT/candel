/* Independent snapshot comparator. No fetching, credentials, prices, account access or
 * installed profile. Supply five public reference *snapshots*; they are not redistributed.
 * See docs/qa-reference-coverage.md. This compares listing lookup, NOT pricing entitlement. */
import assert from 'node:assert/strict';
import {readFileSync,statSync} from 'node:fs';
import {resolve,join} from 'node:path';import {pathToFileURL} from 'node:url';import {createHash} from 'node:crypto';
const [rootArg,dirArg]=process.argv.slice(2);
if(!rootArg||!dirArg){console.error('Usage: node scripts/compare-reference-snapshots.mjs <candidate checkout> <directory containing stocks.wire etf.wire nasdaq.wire nasdaq-other.wire taiwan.wire>');process.exit(2);}
const root=resolve(rootArg),dir=resolve(dirArg);
const {unpackDirectory,prepareDirectory,browseDirectory}=await import(pathToFileURL(join(root,'apps/candel-site/js/catalog.mjs')));
const digests={},sourceTimes={};
function source(name,max){const p=join(dir,name+'.wire');assert(statSync(p).size<=max);const b=readFileSync(p);digests[name]=createHash('sha256').update(b).digest('hex');return b.toString('utf8').replace(/^\uFEFF/,'');}
function pipeFile(name){const lines=source(name,8e6).trim().split(/\r?\n/),hd=lines.shift().split('|');assert(lines.at(-1).startsWith('File Creation Time: '));sourceTimes[name]=lines.pop().split('|')[0].slice(20);return lines.map(line=>Object.fromEntries(line.split('|').map((x,i)=>[hd[i],x])));}
const pack=prepareDirectory(['stocks','etf'].map(k=>unpackDirectory(source(k,50e6),k)));
const table=new Map();
const relevant=new Set(['XNGS','XNMS','XNCM','XNAS','XNYS','XASE','ARCX','XTAI']);
const exactKey=s=>s.trim().toUpperCase();
let hits=0,all;
for(let p=0;;p++){
  const result=browseDirectory(pack,'all',p,100);all=result.total;
  for(const item of result.items){hits++;if(!relevant.has(item.mic))continue;const key=exactKey(item.symbol);
    if(!table.has(key))table.set(key,[]);table.get(key).push(item);}
  if(hits>=result.total)break;assert.equal(result.items.length,100);
}
assert.equal(hits,all);
const officialNames={nasdaq:'Nasdaq Global Select/Global/Capital, non-test plain equity or flagged ETF',nyse:'NYSE/NYSE American/NYSE Arca, non-test plain equity or flagged ETF',twse:'Taiwan Stock Exchange session file, four-digit nonzero-leading codes with a positive published close'};
const report={method:'Exact, case-insensitive official symbol AND segment/MIC/currency/equity-vs-ETF test. No punctuation folding or fuzzy names. Nasdaq aggregate XNAS is shown separately. Official ACT/CQS/Nasdaq alternative spellings are tried only if present in the official file. No entitlement or trading inference.',provider_selectable_listings:all,benchmarks:{}};
const plainName=/(?:^|[\s,-])(?:common stocks?|common shares?|ordinary shares?|american depositary (?:shares?|receipts?)|american depository (?:shares?|receipts?))\b/i;
// A warrant/unit name may mention the common stock inside it. Exclude derivative,
 // preference and fixed-income descriptions, rather than overstating a plain-equity gap.
const compound=/\b(?:warrants?|rights?|units?|notes?|bonds?|debentures?|preferred|preference|when[ -](?:issued|distributed))\b/i;
const instrumentKind=r=>r.ETF==='Y'?'etf':r.ETF==='N'&&plainName.test(r['Security Name']||'')&&!compound.test(r['Security Name']||'')?'stock':null;
function compare(which,entries){
 const bins={exact:0,aggregate_only:0,wrong_type_or_currency:0,other_segment:0,no_same_venue_symbol:0},examples={};let n=0;
 for(const e of entries){n++;const items=e.symbols.flatMap(s=>table.get(exactKey(s))||[]);const family=items.filter(i=>e.venues.includes(i.mic)||e.group?.includes(i.mic));
   const qualified=i=>(e.type==='any'||(i.type==='ETF'?'etf':'stock')===e.type)&&i.currency===e.ccy;
   let key;
   if(family.some(i=>i.mic===e.mic&&qualified(i)))key='exact';
   else if(e.group&&family.some(i=>e.group.includes(i.mic)&&qualified(i)))key='aggregate_only';
   else if(family.some(i=>i.mic===e.mic))key='wrong_type_or_currency';
   else if(family.length)key='other_segment';
   else key='no_same_venue_symbol';
   bins[key]++;if(key!=='exact'){const arr=examples[key]??=[];if(arr.length<8)arr.push(e.symbols[0]);}
 }
 assert.equal(Object.values(bins).reduce((a,b)=>a+b,0),n);
 report.benchmarks[which]={reference:officialNames[which],denominator:n,...bins,examples};
}
const cat={Q:'XNGS',G:'XNMS',S:'XNCM'},nasdaqMics=[...Object.values(cat),'XNAS'];
const ns=pipeFile('nasdaq').filter(r=>r['Test Issue']==='N'&&cat[r['Market Category']]&&instrumentKind(r));
compare('nasdaq',ns.map(r=>({mic:cat[r['Market Category']],venues:nasdaqMics,group:['XNAS'],ccy:'USD',type:instrumentKind(r),symbols:[r.Symbol]})));
const nyMap={N:'XNYS',A:'XASE',P:'ARCX'};
const ny=pipeFile('nasdaq-other').filter(r=>r['Test Issue']==='N'&&nyMap[r.Exchange]&&instrumentKind(r));
compare('nyse',ny.map(r=>({mic:nyMap[r.Exchange],venues:Object.values(nyMap),ccy:'USD',type:instrumentKind(r),symbols:[...new Set([r['ACT Symbol'],r['CQS Symbol'],r['NASDAQ Symbol']].filter(Boolean))]})));
const tw=JSON.parse(source('taiwan',8e6));assert(Array.isArray(tw)&&tw.length);sourceTimes.twse=[...new Set(tw.map(r=>r.Date))].sort();
const twCodes=[...new Set(tw.filter(r=>/^[1-9]\d{3}$/.test(r.Code)&&Number(r.ClosingPrice)>0).map(r=>r.Code))];
compare('twse',twCodes.map(s=>({symbols:[s],mic:'XTAI',venues:['XTAI'],ccy:'TWD',type:'any'})));
report.source_times=sourceTimes;report.sha256=digests;report.checked_utc=new Date().toISOString();
console.log(JSON.stringify(report,null,2));
