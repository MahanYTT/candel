/* Candel. AGPL-3.0-or-later. Independent private comparison of source omissions.
 * No MIC filled from another dataset, no price, no remote access. The exact
 * issuer comparison is evidence about the separately published US file only.
 */
import assert from 'node:assert/strict';import {readFileSync} from 'node:fs';import {join} from 'node:path';import {spawnSync} from 'node:child_process';
import {visitRows,prepareDirectory,unpackDirectory,searchDirectory} from '../apps/candel-site/js/catalog.mjs';
import {LocalUsDirectory} from '../apps/candel-site/js/us-file-index.mjs';
const [bin,dir,...paths]=process.argv.slice(2);
if(!bin||!dir||paths.length!==2)throw Error('Usage: node scripts/qa-unresolved-us-venues.mjs PATH_TO_catalog_check NATIVE_CACHE NASDAQLISTED_FILE OTHERLISTED_FILE');
const refs=new LocalUsDirectory();refs.import(paths.map(p=>readFileSync(p,'utf8')));
const groups=[],incomplete=[];
for(const [kind,path] of [['stocks','stocks-v1.cache'],['etf','etfs-v1.cache']]){
 const bytes=readFileSync(join(dir,path));assert.equal(bytes.subarray(0,8).toString(),'CNDRIDX1');const t=Number(bytes.readBigUInt64LE(8))*1000;
 assert.ok(Date.now()>=t&&Date.now()-t<7200000,'expected a genuinely current vendor snapshot');
 const wire=new TextDecoder('utf-8',{fatal:true}).decode(bytes.subarray(16));groups.push(unpackDirectory(wire,kind,t));let header;
 visitRows(wire,';',650001,raw=>{if(!header){header=raw;return;}const r=Object.fromEntries(header.map((k,i)=>[k,raw[i]]));
   if(kind==='etf'&&r.country==='United States'&&!r.mic_code&&!r.exchange)incomplete.push([r.symbol,r.name]);});
}
const publicDir=prepareDirectory(groups),checks=[],notCorroborated=[],alsoIdentified=[];
for(const [ticker,name] of incomplete){
 const local=refs.page(ticker,'etfs',0,100).items.filter(o=>o.symbol===ticker&&o.name===name.trim());
 if(local.length!==1){notCorroborated.push(ticker);continue;}
 const x=local[0],q=x.mic+':'+x.symbol;
 assert.equal(x.provider,'reference');assert.equal(x.currency,null);assert.equal(x.type,'ETF');
 const official=refs.page(q);assert.ok(official.items.some(r=>r.symbol===ticker&&r.mic===x.mic&&r.provider==='reference'&&r.currency===null));
 const commercial=searchDirectory(publicDir,q);
 assert.match(commercial.warning,/no verified venue/);
 if(commercial.total){assert.ok(commercial.items.every(r=>r.mic===x.mic&&r.symbol===ticker));alsoIdentified.push(q);}
 else checks.push(q);
}
if(checks.length){
 const result=spawnSync(bin,['--cache-dir',dir,...checks],{encoding:'utf8',timeout:60000,maxBuffer:2<<20});
 if(result.error||result.status!==0)throw result.error??Error(result.stderr||'native directory check failed');
 const rows=result.stdout.trim().split(/\r?\n/).map(x=>JSON.parse(x));assert.equal(rows.length,checks.length);
 for(let i=0;i<rows.length;i++){assert.equal(rows[i].query,checks[i]);assert.equal(rows[i].hits_in_window,0);assert.match(rows[i].warning,/no verified venue/);}
}
console.log(JSON.stringify({scope:'US ETFs with both venue fields missing in the chosen commercial file, compared by exact original ticker/name/ETF flag against separate selected US source files. No price, unit, entitlement or vendor venue inferred.',incomplete_us_etfs:incomplete.length,official_metadata_only:checks,vendor_has_additional_qualified_row:alsoIdentified,not_corroborated:notCorroborated},null,2));
