/* Candel. AGPL-3.0-or-later. Independent, offline ACT/CQS/Nasdaq spelling census.
 * Supply two original directory files and a built current verify_us_import. No network,
 * embedded instrument universe, quote reads, broker actions or live-profile access.
 */
import assert from 'node:assert/strict';
import {readFileSync,statSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {LocalUsDirectory} from '../apps/candel-site/js/us-file-index.mjs';
const [exe,...paths]=process.argv.slice(2);
if(!exe||paths.length!==2)throw Error('Usage: node scripts/qa-us-qualified.mjs PATH_TO_verify_us_import NASDAQLISTED_FILE OTHERLISTED_FILE');
const micByMarket={Q:'XNGS',G:'XNMS',S:'XNCM'},micByExchange={N:'XNYS',A:'XASE',P:'ARCX',Z:'BATS',V:'IEXG',F:'TXSE'};
const inputs=[],editions=[],canonical=new Map(),literals=new Map(),folds=new Map(),nasdaq=[];
function add(map,k,canonical){if(!map.has(k))map.set(k,new Set());map.get(k).add(canonical);}
for(const path of paths){
 assert.ok(statSync(path).size<=(8<<20));const bytes=readFileSync(path),text=new TextDecoder('utf-8',{fatal:true}).decode(bytes);inputs.push(text);
 const lines=text.trimEnd().split(/\r?\n/);const names=lines.shift().split('|'),footer=lines.pop();
 assert.match(footer,/^File Creation Time: /);
 const listed=names.includes('Market Category'),code=names.indexOf(listed?'Symbol':'ACT Symbol'),market=names.indexOf(listed?'Market Category':'Exchange'),test=names.indexOf('Test Issue');
 const aliases=listed?[]:['CQS Symbol','NASDAQ Symbol'].map(k=>names.indexOf(k));let rows=0;
 for(const line of lines){
   if(!line.trim())continue;const fields=line.split('|');assert.equal(fields.length,names.length);if(fields[test]==='Y')continue;assert.equal(fields[test],'N');
   const mic=(listed?micByMarket:micByExchange)[fields[market]];if(!mic)continue;
   const symbol=fields[code].trim(),id=mic+':'+symbol;assert.ok(!canonical.has(id),'adjudicate duplicate source record separately');canonical.set(id,id);rows++;
   if(listed)nasdaq.push([symbol,id]);
   for(const spelling of [symbol,...aliases.map(j=>fields[j].trim())].filter(Boolean)){
     const key=mic+':'+spelling;add(literals,key,id);add(folds,key.toUpperCase(),id);
   }
 }
 editions.push({fileset:listed?'nasdaqlisted':'otherlisted',reported_file_creation_footer:footer.split('|')[0],sha256:createHash('sha256').update(bytes).digest('hex'),known_non_test:rows});
}
const cases=[];
for(const [query,candidates] of literals){
 const want=canonical.get(query)??(candidates.size===1?[...candidates][0]:null);cases.push([query,want]);
}
// For folded-only queries, capital and lowercase letters can distinguish issuers
// on the same venue. Confirm that an ambiguous unreported spelling is withheld.
const caseCollisions=[];
for(const [key,results] of folds){if(results.size<2)continue;
 const colon=key.indexOf(':'),variant=key.slice(0,colon+1)+key.slice(colon+1).toLowerCase();
 if(!literals.has(variant)){cases.push([variant,null]);caseCollisions.push({query:variant,identities:[...results].sort()});}
}
const family=new Map();for(const [name,id] of nasdaq)add(family,name,id);
let aggregate=0;for(const [name,ids] of family){if(ids.size===1){cases.push(['XNAS:'+name,[...ids][0]]);aggregate++;}}
const web=new LocalUsDirectory();web.import(inputs);
for(const [q,expected] of cases){
 const r=web.page(q);if(expected===null){assert.equal(r.total,0,q);assert.match(r.warning,/capitalization/);}
 else{assert.equal(r.total,1,q);const o=r.items[0];assert.equal(o.mic+':'+o.symbol,expected,q);assert.equal(o.provider,'reference');assert.equal(o.currency,null);}
}
const native=spawnSync(exe,['--check-qualified',...paths],{input:JSON.stringify(cases),encoding:'utf8',timeout:120_000,maxBuffer:2<<20});
if(native.error||native.status!==0)throw native.error??Error(native.stderr||'native spelling check failed');const n=JSON.parse(native.stdout);assert.equal(n.native_verified,cases.length);
console.log(JSON.stringify({scope:'Two selected US reference editions, not a census of all real-time stocks. Metadata only.',editions,distinct_published_qualified_spellings:literals.size,additional_nasdaq_operating_mic_queries:aggregate,case_collisions:caseCollisions,browser_verified:cases.length,...n},null,2));
