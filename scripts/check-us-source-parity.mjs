// Independently compares both shipped parsers to the source file contents (offline).
// No downloads, implicit user paths or vendor records stored in the repository.
import assert from 'node:assert/strict';
import {readFileSync,statSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {parseUsReference} from '../apps/candel-site/js/us-reference.mjs';
const [exe,...files]=process.argv.slice(2);
if(!exe||files.length!==2)throw new Error('Usage: node scripts/check-us-source-parity.mjs PATH_TO_verify_us_import NASDAQLISTED_FILE OTHERLISTED_FILE');
const proc=spawnSync(exe,['--emit-identities',...files],{encoding:'utf8',maxBuffer:24*1024*1024,timeout:60000});
if(proc.error||proc.status!==0)throw proc.error??new Error(proc.stderr||'native importer failed');
const native=JSON.parse(proc.stdout);
const micMap={Q:'XNGS',G:'XNMS',S:'XNCM',A:'XASE',N:'XNYS',P:'ARCX',Z:'BATS',V:'IEXG',F:'TXSE'};
const results=[];
for(let i=0;i<2;i++){
 const path=files[i]; if(statSync(path).size>8388608)throw new Error('Expected official directory up to 8 MiB');
 const body=readFileSync(path),txt=new TextDecoder('utf-8',{fatal:true}).decode(body),web=parseUsReference(txt);
 const lines=txt.trimEnd().split(/\r?\n/); const header=lines.shift().split('|'),footer=lines.pop();
 const stock=header.indexOf('Market Category')!==-1;
 const ix=key=>{const index=header.indexOf(key);assert.notEqual(index,-1);return index;};
 const itest=ix('Test Issue'),isymbol=ix(stock?'Symbol':'ACT Symbol'),iname=ix('Security Name'),imic=ix(stock?'Market Category':'Exchange'),ietf=ix('ETF');
 const official=new Map(), browser=new Map(), desktop=new Map();let excludedTests=0;let unknownMICs=0;let outerWhitespaceNames=0;
 const ident=(mic,symbol)=>mic+'\u001f'+symbol;
 for(const line of lines){if(!line.trim())continue;const row=line.split('|');if(row[itest]==='Y'){excludedTests++;continue;}const mic=micMap[row[imic]];if(!mic){unknownMICs++;continue;}
   assert.equal(row[itest],'N');assert.equal(row.length,header.length);const key=ident(mic,row[isymbol]);assert.ok(!official.has(key),'source contains duplicate canonical identity: adjudication required');if(row[iname].trim()!==row[iname])outerWhitespaceNames++;official.set(key,[row[iname].trim(),row[ietf]]);
 }
 let observedNull=0;for(const x of web.rows){const key=ident(x.mic,x.symbol);assert.ok(!browser.has(key));browser.set(key,[x.name,x.type]);assert.equal(x.currency,null);assert.equal(x.provider,'reference');observedNull++;}
 for(const [mic,symbol,name,kind] of native[i].identities){const key=ident(mic,symbol);assert.ok(!desktop.has(key));desktop.set(key,[name,kind]);}
 assert.equal(web.excludedTest,excludedTests);assert.equal(web.unmapped,unknownMICs);assert.equal(web.conflicts,0);assert.equal(desktop.size,official.size);assert.equal(browser.size,official.size);assert.equal(native[i].price_eligible,0);assert.equal(native[i].null_currencies,official.size);
 for(const [key,[name,etf]] of official){assert.ok(desktop.has(key)&&browser.has(key),key);assert.deepEqual(desktop.get(key),browser.get(key));const [actual,klass]=desktop.get(key);assert.equal(actual,name,key);assert.equal(klass==='ETF',etf==='Y',key);}
 const m=/File Creation Time:\s*(\d{2})(\d{2})(\d{4})(\d{2}):(\d{2})\|/.exec(footer);assert.ok(m);assert.equal(web.createdLocal,m[3]+'-'+m[1]+'-'+m[2]+' '+m[4]+':'+m[5]);assert.ok(native[i].warning.includes(web.createdLocal));
 results.push({source:native[i].source,both_files_loaded_together:native[i].pair_union_verified,source_creation_time_as_reported:web.createdLocal,source_timezone:'unspecified',input_sha256:createHash('sha256').update(body).digest('hex'),all_known_non_test_rows:official.size,matched_by_exact_mic_ticker_outer_trimmed_name_and_etf_flag:desktop.size,names_with_outer_whitespace:outerWhitespaceNames,excluded_test:excludedTests,unknown_mic:unknownMICs,reference_only_no_currency:observedNull,venues:native[i].by_venue,conservative_classes:native[i].class});
}
const total=results.reduce((a,r)=>a+r.all_known_non_test_rows,0);assert.ok(results.every(r=>r.both_files_loaded_together===total));
console.log(JSON.stringify({scope:'Two selected official US files in the exact captured editions; metadata only, not quotes, not every world exchange.',results},null,2));
