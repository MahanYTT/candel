/* Candel. AGPL-3.0-or-later. All rows below are offline synthetic regressions. */
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {unpackDirectory,prepareDirectory,searchDirectory,parseQuery,suggestions,exactStocks} from '../../apps/candel-site/js/catalog.mjs';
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
