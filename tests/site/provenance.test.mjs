/* Test-only market integrity examples; never delivered as product observations. */
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {decimal,compareDecimals,parseFinancialJson} from '../../apps/candel-site/js/decimal.mjs';
import {instrument,history,parseTD,parseCB,validateBar,notFuture} from '../../apps/candel-site/js/market.mjs';
import {parseLocal,csvOf} from '../../apps/candel-site/js/import.mjs';
const a=instrument('twelve','A','Alpha','Exchange A','XTST','Example','GBp','Common Stock');
const meta={symbol:'A',exchange:'Exchange A',mic_code:'XTST',currency:'GBp',type:'Common Stock',interval:'1day'};
const row={datetime:'1963-04-04',open:'90071992.54740992',high:'90071992.54740994',low:'90071992.54740991',close:'90071992.54740993',volume:'5'};
test('exact source lexemes survive double rounding through CSV and file re-import',()=>{
 const s=parseTD({meta,values:[row]},a,'1day'),csv=csvOf(s);
 assert.match(csv,/Date,Open,High,Low,Close,Volume/);assert.match(csv,/90071992\.54740993,5/);
 assert.equal(parseLocal(csv).bars[0].raw.c,row.close);assert(s.bars[0].t<0);
});
test('cash quote type, symbol, venue, segment and unit must all match',()=>{
 for(const bad of [{exchange:'Other exchange'},{mic_code:'XALT'},{currency:'GBP'},{type:'ETF'},{type:undefined},{symbol:'B'}]){
  assert.throws(()=>parseTD({meta:{...meta,...bad},values:[row]},a,'1day'),/different listing/);
 }
});
test('unverified metadata never consumes a paid request',async()=>{
 for(const i of [{...a,currency:''},{...a,mic:''},{...a,type:'Warrant'}]){
   let n=0;await assert.rejects(history(i,'1day','fixture',null,async()=>{n++;}),/verified/);assert.equal(n,0);
 }
});
test('history explicitly requests unadjusted rather than silently accepting split-adjusted default',async()=>{
 let url;await history(a,'1day','fixture',null,async u=>{url=new URL(u);return new Response(JSON.stringify({meta,values:[row]}));});
 assert.equal(url.searchParams.get('adjust'),'none');assert.equal(url.searchParams.get('type'),'Common Stock');assert.equal(url.searchParams.get('dp'),'8');
});
test('date bounds permit prior-to-epoch stocks, reject future venue observations',()=>{
 const n=Date.UTC(2026,1,1,23);assert.equal(notFuture(n-60000,false,n),n-60000);
 assert.throws(()=>notFuture(n+2*86400000,true,n));assert.throws(()=>notFuture(n+61000,false,n));
 assert.throws(()=>parseTD({meta,values:[{...row,datetime:'2200-01-02'}]},a,'1day'));
 assert.throws(()=>parseCB([[null,1,2,1,2,3]]));assert.throws(()=>parseCB([[8200000000,1,2,1,2,3]]));
});
test('market JSON number lexemes retain exact price and escaped strings',()=>{
 const p=parseFinancialJson('{"value":90071992.54740993,"ticker":"123\\\"45","short":1.20e-5,"nil":null}');
 assert.equal(p.value,'90071992.54740993');assert.equal(p.short,'1.20e-5');assert.equal(p.ticker,'123"45');assert.equal(p.nil,null);
 assert.throws(()=>parseFinancialJson('{0:12}'));assert.throws(()=>parseFinancialJson('{"value":01}'));
});
test('exact decimal range validation rejects OHLC that rounds to the same double',()=>{
 const a='90071992.54740993',b='90071992.54740994';assert(compareDecimals(decimal(a),decimal(b))<0);
 assert.throws(()=>validateBar(41000,b,a,a,a,1));assert.equal(validateBar(41000,a,b,a,b,1).raw.h,b);
});
test('public exports use the canonical daily/time-millisecond schemas, legacy ISO remains accepted',()=>{
 const iso='timestamp,open,high,low,close,volume\n1968-12-01T10:00:00Z,1,2,1,2,\n';const s=parseLocal(iso);
 const x=csvOf(s);assert.match(x,/^timestamp_ms,open,high,low,close,volume/);assert.deepEqual(parseLocal(x).bars,s.bars);
 const d=csvOf(parseLocal('Date,Open,High,Low,Close,Volume\n2026-03-16,1,2,1,2,1'));assert.match(d,/^Date,Open,High,Low,Close,Volume/);
});

test('CSV values must already exist, arbitrary past intraday offsets retained',()=>{assert.throws(()=>parseLocal('date,open,high,low,close\n2200-01-02,1,2,1,2'),/future/);const s=parseLocal('timestamp_ms,open,high,low,close\n1370000012345,1,2,1,2');assert.equal(s.bars[0].t,1370000012345);});
