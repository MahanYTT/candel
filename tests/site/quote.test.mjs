import test from 'node:test';
import assert from 'node:assert/strict';
import {instrument} from '../../apps/candel-site/js/market.mjs';
import {parseVendorQuote,parseNodeQuote,vendorQuote,nodeQuote,visibleMarketState} from '../../apps/candel-site/js/quote.mjs';
const date='2020-03-19',received=Date.UTC(2020,2,19,12,30,1);
const listing=instrument('twelve','AbC','Example','LSE','XLON','United Kingdom','GBp','Common Stock');
const base={symbol:'AbC',exchange:'LSE',mic_code:'XLON',currency:'GBp',datetime:date,close:'1230.00000010',
  previous_close:null,last_quote_at:received/1000-1,is_market_open:true,timestamp:1234};
const node=()=>({schema_version:1,provider:'Twelve Data',source:'regular_session_quote',delayed_possible:true,
 listing:{symbol:'AbC',exchange:'LSE',mic_code:'XLON',currency:'GBp',instrument_type:'Common Stock'},
 session_date:date,close:base.close,previous_close:'1200.00',last_minute_at_ms:null,market_open_at_receipt:false,
 received_at_ms:received,reference_retrieved_at_ms:received-65000,state_expires_at_ms:received+60000});
const ok=x=>new Response(JSON.stringify(x),{headers:{'content-type':'application/json'}});
test('actual quote vs source date vs latest minute vs when checked stay distinct',()=>{
 const q=parseVendorQuote(base,listing,received);assert.equal(q.close,base.close);assert.equal(q.previous,null);assert.equal(q.minute,received-1000);
 assert.equal(visibleMarketState(q,received),true);assert.equal(visibleMarketState(q,received+59999),true);assert.equal(visibleMarketState(q,received+60000),null);
 assert.equal(parseVendorQuote({...base,last_quote_at:null},listing,received).minute,null);
 for(const patch of [{symbol:'ABC'},{mic_code:'XPAR'},{currency:'GBP'},{exchange:'LSE2'},{type:'ETF'},{datetime:'2020-03-25'},
   {last_quote_at:(received+120000)/1000},{close:null},{previous_close:'0'}, {is_market_open:1}])assert.throws(()=>parseVendorQuote({...base,...patch},listing,received));
});
test('same-origin node requires typed identity, nullable price and verified clocks',async()=>{
 const q=parseNodeQuote(node(),listing,received);assert.equal(q.previous,'1200.00');assert.equal(q.marketOpen,false);
 assert.equal(visibleMarketState(q,received+86400000),null);
 for(const p of [{provider:'Other'},{source:'historical_bar'},{state_expires_at_ms:received+86400000},{listing:{...node().listing,currency:'GBP'}}])assert.throws(()=>parseNodeQuote({...node(),...p},listing,received));
 const read=await nodeQuote(listing,'http://127.0.0.1:8787',null,async(u,o)=>{const a=new URL(u);assert.equal(a.pathname,'/api/v1/market/quote');assert.equal(a.searchParams.get('currency'),'GBp');assert.equal(o.credentials,'omit');return ok(node());});
 assert.equal(read.close,base.close);
});
test('explicit quote rechecks reference for free and never sends its key to a wrong place',async()=>{
 const valid={symbol:'AbC',exchange:'LSE',mic_code:'XLON',currency:'GBp',type:'Common Stock',name:'Example'};
 const calls=[];const fakeKey='isolated-nonsecret-test-input';
 const got=await vendorQuote(listing,fakeKey,null,async(u,o)=>{const a=new URL(u);calls.push([a,o]);assert.equal(a.hostname,'api.twelvedata.com');assert.ok(!a.href.includes(fakeKey));
   if(a.pathname==='/stocks'){assert.ok(!o.headers.Authorization);return ok({data:[valid]});}
   assert.equal(a.pathname,'/quote');assert.equal(a.searchParams.get('prepost'),'false');assert.equal(o.headers.Authorization,'apikey '+fakeKey);return ok(base);});
 assert.equal(got.session,date);assert.equal(calls.length,2);
 for(const directory of [[],[{...valid,currency:'GBP'}],[valid,valid]]){let count=0;await assert.rejects(vendorQuote(listing,fakeKey,null,async()=>{count++;return ok({data:directory});}),/No paid quote/);assert.equal(count,1);}
 await assert.rejects(vendorQuote(listing,'',null,()=>assert.fail()),e=>e.code==='key');
 await assert.rejects(vendorQuote({...listing,provider:'reference'},fakeKey,null,()=>assert.fail()),e=>e.code==='integrity');
});
