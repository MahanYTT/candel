/* Offline source-contract tests. No upstream calls, user credentials or financial trades. */
import assert from 'node:assert/strict';
import test from 'node:test';
import {fetchSource,TD,CB,history,instrument,directoryCooldowns,mergeDirectoryCooldowns,retryAt} from '../../apps/candel-site/js/market.mjs';
import {vendorQuote} from '../../apps/candel-site/js/quote.mjs';
const share=instrument('twelve','A','QA stock','EX','XQAA','Example','USD','Common Stock');
const meta={symbol:'A',exchange:'EX',mic_code:'XQAA',type:'Common Stock',currency:'USD',interval:'1day',exchange_timezone:'UTC'};
const j=(data,status=200,headers={})=>new Response(JSON.stringify(data),{status,headers:{'Content-Type':'application/json',...headers}});
const listing={...meta,name:'QA stock',country:'Example'};
const t0=Date.UTC(2026,0,20,12),hint=(seconds)=>({'Retry-After':String(seconds)});
test('direct desk call selects effective deadline across a provider-wide hold AND its method hold; unrelated endpoints retain shorter independent limit',async()=>{
  let t=t0,network=0,resolve503,resolve429;const gates=new Map(),now=()=>t;const call=(path,f)=>fetchSource(TD+path,{now,gates,fetcher:async()=>{network++;return f();}});
  const route=call('quote',()=>new Promise(r=>resolve503=r));const wide=call('time_series',()=>new Promise(r=>resolve429=r));
  resolve503(j({},503,hint(120)));await assert.rejects(route,e=>e.httpStatus===503&&e.retryAt===t0+120000);
  resolve429(j({status:'error',code:429},200,hint(15)));await assert.rejects(wide,e=>e.httpStatus===429&&e.retryAt===t0+15000);
  const shouldNotRun=()=>{throw Error('Network attempt in known quiet period');};
  await assert.rejects(call('quote?symbol=A',shouldNotRun),e=>e.retryAt===t0+120000);
  await assert.rejects(call('symbol_search',shouldNotRun),e=>e.retryAt===t0+15000);
  assert.equal(network,2);t+=15000;assert.deepEqual(await call('time_series',()=>j({ok:true})),{ok:true});
  await assert.rejects(call('quote',shouldNotRun),e=>e.httpStatus===503&&e.retryAt===t0+120000);
  t=t0+120000;assert.deepEqual(await call('quote',()=>j({ok:true})),{ok:true});assert.equal(network,4);
});
test('real history and quote functions: 503 on history permits a legitimate exact-identity quote, then 418 holds both credentials and endpoints',async()=>{
  let time=t0,seen=[],mode='method';const previous=Date.now;Date.now=()=>time;
  const f=async (url,options)=>{
    const u=new URL(url);seen.push([u.pathname,Boolean(options.headers.Authorization)]);
    if(u.pathname==='/time_series')return mode==='method'?j({code:503,status:'error',message:'do not echo private provider text'},200,hint(120)):
      j({meta,values:[{datetime:'2026-01-19',open:'10',high:'12',low:'9',close:'11',volume:'0'}]});
    if(u.pathname==='/stocks')return j({data:[listing]});
    if(u.pathname==='/quote')return mode==='global'?j({code:418,status:'error',message:'qa sensitive text'},200,hint(180)):j({...meta,datetime:'2026-01-19',close:'11',previous_close:'10'});
    throw Error('unrecognized');
  };
  try{
    await assert.rejects(history(share,'1day','fixture-one',null,f),e=>e.code==='service'&&e.httpStatus===503&&!e.message.includes('private'));
    const snapshot=await vendorQuote(share,'fixture-two',null,f);assert.equal(snapshot.close,'11');assert.equal(snapshot.currency,'USD');
    assert.deepEqual(seen,[['/time_series',true],['/stocks',false],['/quote',true]]);mode='global';
    await assert.rejects(vendorQuote(share,'fixture-two',null,f),e=>e.httpStatus===418&&e.providerRetryAt===t0+180000&&!e.message.includes('sensitive'));
    const n=seen.length;
    await assert.rejects(history(share,'1day','fixture-replaced',null,f),e=>e.httpStatus===418&&e.retryAt===t0+180000);
    await assert.rejects(vendorQuote(share,'fixture-replaced',null,f),e=>e.httpStatus===418);
    assert.equal(seen.length,n);
    const independent=await fetchSource(CB+'products',{fetcher:async()=>j([])});assert.deepEqual(independent,[]);
    time+=180000;mode='healthy';assert.equal((await history(share,'1day','fixture-new',null,f)).bars[0].raw.c,'11');
  }finally{Date.now=previous;}
});

test('worker handoff accepts only bounded upstream method/status/deadline state, strips arbitrary fields and never shortens a hold',()=>{
  const gates=new Map(),until=t0+90000;
  const valid={scope:'provider',code:429,until,reported:until};
  // This is local schema validation, not a financial input or a real credential.
  const packet=[{...valid,extra:'ignored QA field'},{...valid,scope:'stocks',code:503},{...valid,scope:'unknown'},
    {...valid,scope:'quote',code:418},{...valid,scope:'etf',until:NaN},{...valid,scope:'time_series',code:503,reported:null}];
  mergeDirectoryCooldowns(packet,gates,t0);
  assert.deepEqual(directoryCooldowns(gates,t0),[valid,{scope:'stocks',code:503,until,reported:until}]);
  mergeDirectoryCooldowns([{...valid,until:t0+1000,reported:t0+1000}],gates,t0);
  assert.equal(directoryCooldowns(gates,t0)[0].until,until);
  assert.deepEqual(directoryCooldowns(gates,until),[]);
  assert.deepEqual(directoryCooldowns(new Map([[TD+'?filter=private',{until,reported:until,code:418}]]),t0),[]);
  const fresh=new Map();mergeDirectoryCooldowns(Array(7).fill(valid),fresh,t0);assert.equal(fresh.size,0);
});
test('obsolete asctime Retry-After is still explicit GMT, never interpreted in the desktop time zone',()=>{
  const previous=process.env.TZ;
  try{
    process.env.TZ='America/Los_Angeles';
    assert.equal(retryAt('Sun Nov  6 08:49:37 1994',0),Date.UTC(1994,10,6,8,49,37));
  }finally{if(previous===undefined)delete process.env.TZ;else process.env.TZ=previous;}
});
