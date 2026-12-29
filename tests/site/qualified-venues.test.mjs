/* Candel. AGPL-3.0-or-later. All rows below are offline synthetic regressions. */
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {unpackDirectory,prepareDirectory,searchDirectory,parseQuery,suggestions,exactStocks,reportedVenue} from '../../apps/candel-site/js/catalog.mjs';
const routes=readFileSync(new URL('../../crates/candel-feed/tests/fixtures/qualified-exchange-notation.tsv',import.meta.url),'utf8').trim().split(/\r?\n/).filter(l=>!l.startsWith('#')).map(l=>l.split('\t'));
const h='symbol;name;currency;exchange;mic_code;country;type\n',e='symbol;name;currency;exchange;mic_code;country\n';
test('every supported venue shortcut requires its genuine MIC rather than a nearby name or misleading exchange label',async()=>{
 const v=prepareDirectory([unpackDirectory(h+routes.flatMap(([suffix,mic])=>[
   'PROBE;Qualified listing;USD;Example;'+mic+';ZZ;Common Stock',
   'NEAR;Wrong MIC;USD;'+mic+';Z'+mic.slice(1)+';ZZ;Common Stock'
 ]).join('\n')+'\nUNKNOWN;PTT Thailand Bangkok NZ;NZD;Other;ZZZZ;ZZ;Common Stock\n1401@F;Literal identifier;JPY;JPX;XJPX;JP;Common Stock\n','stocks')]);
 for(const [suffix,mic] of routes){
   const q='PROBE.'+suffix.toLowerCase(),r=searchDirectory(v,q);
   assert.deepEqual(r.items.map(o=>[o.symbol,o.mic]),[['PROBE',mic]],q);
   assert.equal(searchDirectory(v,'NEAR.'+suffix).total,0);
 }
 assert.equal(searchDirectory(v,'1401@F.T').items[0].symbol,'1401@F');
 assert.equal(parseQuery('PROBE@XJSE').venue,'XJSE');
 for(const getter of [suggestions,exactStocks]){
   const f=async()=>new Response(JSON.stringify({data:[
     {symbol:'AIR',name:'Unrelated',currency:'NZD',exchange:'XNZE',mic_code:'ZZZZ',type:'Common Stock'},
     {symbol:'AIR',name:'Correct',currency:'NZD',exchange:'Local',mic_code:'XNZE',type:'Common Stock'},
     {symbol:'AIRX',name:'Nearby code',currency:'NZD',exchange:'Local',mic_code:'XNZE',type:'Common Stock'}]}));
   const r=await getter('AIR.NZ',{fetcher:f});assert.deepEqual((r.items??r).map(x=>[x.name,x.mic]),[['Correct','XNZE']]);
 }
});
test('a type filter, invalid literal or punctuation neighbor never resolves to another quoted instrument',()=>{
 const v=prepareDirectory([unpackDirectory(h+'A-A;Stock;USD;E;XNYS;US;Common Stock\nBAD-A;No unit;;E;XNYS;US;Common Stock\n','stocks'),unpackDirectory(e+'A.A;Fund;USD;E;XNYS;US\nBAD.A;Fund;USD;E;XNYS;US\n','etf')]);
 assert.deepEqual(searchDirectory(v,'XNYS:A-A').items.map(x=>x.symbol),['A-A']);
 assert.equal(searchDirectory(v,'XNYS:A-A',0,30,'etfs').total,0);
 assert.deepEqual(searchDirectory(v,'XNYS:A.A').items.map(x=>x.symbol),['A.A']);
 const bad=searchDirectory(v,'XNYS:BAD-A');assert.equal(bad.total,0);assert.equal(bad.unresolved,1);
});

test('unknown dotted input, missing venue and direct quick-search punctuation do not manufacture another issuer',async()=>{
 const v=prepareDirectory([unpackDirectory(h+'ELSE;Really Air ZZ Holdings;USD;Example;XNYS;US;Common Stock\nEX-QQ;Different literal;USD;Example;XNYS;US;Common Stock\nREAL.QQ;Literal class;USD;Example;XNYS;US;Common Stock\n','stocks'),unpackDirectory(e+'CHECK;Unlocated source fund;USD;;;US\nOTHER;Located fund;USD;Example;XNYS;US\n','etf')]);
 for(const q of ['AIR.ZZ','EX.QQ']){const r=searchDirectory(v,q);assert.equal(r.total,0);assert.match(r.warning,/MIC:TICKER/);}
 assert.deepEqual(searchDirectory(v,'REAL.QQ').items.map(o=>o.symbol),['REAL.QQ']);
 assert.equal(searchDirectory(v,'Really Air').items[0].symbol,'ELSE');
 const missing=searchDirectory(v,'TXSE:CHECK');assert.equal(missing.total,0);assert.match(missing.warning,/no verified venue/);
 assert.equal(searchDirectory(v,'TXSE:OTHER').warning,null);
 const fixture=[{symbol:'GO-P',name:'Literal dash',exchange:'Example',mic_code:'XNYS',currency:'USD',type:'Common Stock'},
   {symbol:'GO.P',name:'Literal dot',exchange:'Example',mic_code:'XNYS',currency:'USD',type:'ETF'},
   {symbol:'ELSE',name:'Really Air ZZ Holdings',exchange:'Example',mic_code:'XNYS',currency:'USD',type:'Common Stock'},
   {symbol:'CHECK',name:'Unlocated source fund',exchange:'',mic_code:'',currency:'USD',type:'ETF'}];
 const f=async()=>new Response(JSON.stringify({data:fixture}));
 for(const getter of [suggestions,exactStocks]){const r=await getter('XNYS:GO-P',{fetcher:f});assert.deepEqual((r.items??r).map(x=>x.symbol),['GO-P']);}
 assert.equal((await suggestions('AIR.ZZ',{fetcher:f})).items.length,0);
 assert.match((await suggestions('TXSE:CHECK',{fetcher:f})).warning,/no verified venue/);
});

test('NZX classes are clearly source-reported on exact and free-text matches; a missing code points to official boards, not a guessed issue',()=>{
 const v=prepareDirectory([unpackDirectory(h+'QA010;Bank example;NZD;NZX;XNZE;NZ;Common Stock\n','stocks')]);
 for(const q of ['QA010.NZ','Bank example','XNZE:NOTFOUND']){
   const r=searchDirectory(v,q);assert.ok(r.warning.includes('not a verified equity classification'));assert.ok(r.warning.includes('https://www.nzx.com/markets/NZDX'));
   if(q.endsWith('NOTFOUND')){assert.equal(r.total,0);assert.match(r.warning,/did not confirm XNZE:NOTFOUND/);}
 }
});

test('Taipei Exchange input exposes its separate published report, not a substituted vendor price identity',async()=>{
 const v=prepareDirectory([unpackDirectory(h+'6488;Example supplier;TWD;TWSE;XTAI;TW;Common Stock\n','stocks')]);
 const vendor=searchDirectory(v,'XTAI:6488');assert.equal(vendor.items[0].mic,'XTAI');assert.match(reportedVenue(vendor.items[0]),/Provider venue: XTAI/);assert.match(vendor.warning,/not proof/);
 for(const q of ['6488.TWO','ROCO:6488','6488@ROCO']){
   const r=searchDirectory(v,q);assert.equal(r.total,0);assert.match(r.warning,/ROCO:6488/);assert.match(r.warning,/https:\/\/data\.gov\.tw\/en\/datasets\/11370/);
   const suggestionsResult=await suggestions(q,{fetcher:async()=>new Response(JSON.stringify({data:[]}))});assert.match(suggestionsResult.warning,/ROCO:6488/);
 }
 assert.equal(reportedVenue({provider:'twse',mic:'XTAI',symbol:'2330'}),'XTAI'); // exchange publisher identity stays separate
});

test('full Taiwan source lookups include leading zeros and letters, without calling a missing commercial issue a match',()=>{
 const v=prepareDirectory([unpackDirectory(h+'00679B;Source Fund;TWD;TWSE;XTAI;TW;ETF\n','stocks')]);
 const own=searchDirectory(v,'XTAI:00679B');assert.equal(own.items[0].symbol,'00679B');assert.match(reportedVenue(own.items[0]),/Provider venue/);
 for(const q of ['00679B.TWO','ROCO:00687B','8349A@ROCO']){const r=searchDirectory(v,q);assert.equal(r.total,0);assert.match(r.warning,/ROCO:[0-9]+[AB]/);}
 const missing=searchDirectory(v,'XTAI:8349A');assert.equal(missing.total,0);assert.match(missing.warning,/did not confirm XTAI:8349A/);
});
