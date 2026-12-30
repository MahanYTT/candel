/* Normal provider HTTP response contracts and bounded in-memory source state.
 * No keys, price calls, user files, or external service. */
import test from 'node:test';
import assert from 'node:assert/strict';
import {fetchSource,TD,retryAt} from '../../apps/candel-site/js/market.mjs';
import {createDirectoryWorker,FRESH_MS,MAX_STALE_MS} from '../../apps/candel-site/js/catalog-worker.mjs';

const start=1_800_000_000_000;
const h='symbol;name;currency;exchange;mic_code;country',stocks=h+';type\nA;Example;USD;NYSE;XNYS;US;Common Stock\n',etfs=h+'\nE;Fund;EUR;Euronext;XAMS;Netherlands\n';
const csv=url=>new URL(url).pathname==='/stocks'?stocks:etfs;
const err=(code,body,hint)=>new Response(body||'',{status:code,headers:hint===null?{}:{'Retry-After':hint}});
const state=(out)=>out.at(-1);
for(const business of [false,true])for(const code of [418,429,503]){
  test('directory preserves multi-day deadlines and type for '+(business?'HTTP-200 envelope ':'HTTP status ')+code,async()=>{
    let time=start,calls=0,mode='failure';const out=[],due=start+172800000;
    const hint=code===503?new Date(due).toUTCString():'172800';
    const worker=createDirectoryWorker({now:()=>time,post:m=>out.push(m),fetcher:async url=>{
      ++calls;
      if(mode==='failure'&&new URL(url).pathname==='/stocks')return err(business?200:code,business?JSON.stringify({code,status:'error',message:'private upstream details'}):'private upstream details',hint);
      return new Response(csv(url));}});
    await worker({type:'load',id:1});
    const note=state(out).failed.find(v=>v.kind==='stocks');
    assert.equal(note.status,code);assert.equal(note.providerRetryAt,due);assert.equal(note.retryAt,due);
    assert.ok(!note.message.includes('private'));assert.ok(note.message.includes(new Date(due).toISOString()));
    const pre=calls,global=code===418||code===429;
    assert.equal(pre,global?1:2);assert.equal(state(out).loaded.length,global?0:1);
    time+=300001;await worker({type:'load',force:true,id:2});assert.equal(calls,pre);
    await worker({type:'browse',id:3});const page=state(out);
    if(global){assert.equal(page.type,'error');assert.equal(page.failed.length,2);}
    else {assert.equal(page.type,'result');assert(page.partial);assert.equal(page.total,1);assert.equal(page.items[0].symbol,'E');}
    time=due;mode='healthy';await worker({type:'load',force:true,id:4});await worker({type:'browse',id:5});
    assert.equal(state(out).total,2);assert.equal(state(out).failed.length,0);assert.equal(state(out).partial,false);
  });
}
test('a Retry-After alone must not reject a valid CSV or a failed local file as provider throttling',async()=>{
  let t=start,n=0;const gates=new Map();
  const common={now:()=>t,gates,kind:'reference',fetcher:async()=>{++n;return err(200,stocks,'172800');}};
  assert.equal(await fetchSource(TD+'stocks',common),stocks);assert.equal(await fetchSource(TD+'stocks',common),stocks);assert.equal(n,2);assert.equal(gates.size,0);
  for(const [code,hint,reported] of [[429,'wrong',null],[503,'2028-07-01',null],[429,null,null],[429,'9999999999999999999999999999999999999999999',8640000000000000]]){
    const g=new Map();await assert.rejects(fetchSource(TD+'stocks',{...common,gates:g,fetcher:async()=>err(code,'',hint)}),e=>e.providerRetryAt===reported&&e.httpStatus===code);
  }
  assert.equal(retryAt('10',start),start+10000);
});
test('failed forced refresh keeps original stamp and never resurrects expired data',async()=>{
  let t=start,n=0,mode=0;const out=[];
  const h=createDirectoryWorker({now:()=>t,post:r=>out.push(r),fetcher:async url=>{
    n++;return mode&&new URL(url).pathname==='/stocks'?err(503,'','172800'):new Response(csv(url));}});
  await h({type:'load',id:1});mode=1;t+=30_000;await h({type:'load',id:2,force:true});
  await h({type:'browse',id:3});const partialRefresh=state(out);
  assert(!partialRefresh.partial&&partialRefresh.stale&&partialRefresh.refreshFailed);
  assert.equal(partialRefresh.loaded.find(x=>x.kind==='stocks').asOf,start);
  t=start+MAX_STALE_MS+1;await h({type:'browse',id:4});const expired=state(out);
  assert.equal(expired.type,'error');assert.equal(expired.expired.length,2);assert.equal(expired.expired[0].asOf,start);
  const oldCalls=n;
  // A local clock rollback cannot make evicted metadata eligible again.
  t=start+FRESH_MS/2;await h({type:'browse',id:5});assert.equal(state(out).type,'error');assert.equal(n,oldCalls);
});
test('503 at one method is not a provider-wide outage and a longer concurrent deadline is never shortened',async()=>{
  const gates=new Map(),clock=()=>start;let n=0;
  const call=(path,f)=>fetchSource(TD+path,{now:clock,gates,fetcher:async()=>{n++;return f();}});
  await assert.rejects(call('stocks',()=>err(503,'','90000')),e=>e.code==='service'&&e.providerRetryAt===start+90000000);
  assert.deepEqual(await call('etf',()=>new Response('{"ok":true}')),{ok:true});
  assert.equal(n,2);
  let release;const delay=new Promise(resolve=>release=resolve);
  const a=call('quote',async()=>{await delay;return err(429,'','8');});
  const b=call('time_series',()=>err(418,'','172800'));
  await assert.rejects(b,e=>e.code==='limited'&&e.providerRetryAt===start+172800000);
  release();await assert.rejects(a,e=>e.code==='limited'&&e.providerRetryAt===start+172800000);
  const before=n;await assert.rejects(call('etf',()=>new Response('{}')),e=>e.code==='limited');assert.equal(n,before);
});
