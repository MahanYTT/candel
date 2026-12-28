import test from 'node:test';
import assert from 'node:assert/strict';
import {instrument} from '../../apps/candel-site/js/market.mjs';
import {nodeDirectory,nodeOfficialClose,parseNodeDirectory,parseOfficialClose,twseEligible} from '../../apps/candel-site/js/node-reference.mjs';
const at=Date.UTC(2026,11,28,8),time='2026-12-24';
const taipei=instrument('twelve','2330','Test issuer','TWSE','XTAI','Taiwan','TWD','Common Stock');
const close=()=>({schema_version:1,provider:'TWSE',source:'official_session_close',is_intraday:false,timezone:'Asia/Taipei',session_date:time,
  received_at_ms:at,reference_checked_at_ms:at,close:'1800.04000000',
  listing:{symbol:'2330',exchange:'TWSE',mic_code:'XTAI',currency:'TWD',instrument_type:'Common Stock'},
  attribution:'Taiwan Stock Exchange',dataset_url:'https://data.gov.tw/en/datasets/11549',license_url:'https://data.gov.tw/en/license'});
const base={kind:'all',page:0,pageSize:2,query:'',snapshot:null},hash='f'.repeat(64);
const row=(s)=>({market_provider:'twelve',symbol:s,mic_code:'XLON',exchange:'LSE',currency:'GBp',instrument_type:'Common Stock',name:'',reference_source:'Twelve Data'});
const directory=()=>({schema_version:1,source:'node_reference_catalog',scope:'Provider metadata',page:0,page_size:2,total:2,query:'',kind:'all',previous_page:null,next_page:null,partial:false,stale:false,
  universe_complete:false,warning:null,snapshot_id:hash,listings:[row('A'),row('B')],sources:[{id:'stocks',label:'stocks',state:'fresh',raw_rows:2,identifiable_rows:2,retrieved_unix_ms:at,warning:null}]});
const ok=(x)=>new Response(JSON.stringify(x),{headers:{'content-type':'application/json'}});

test('official report uses source date and precision, not today or another provider',()=>{
  const got=parseOfficialClose(close(),taipei,at);assert.equal(got.session,time);assert.equal(got.close,'1800.04000000');assert.equal(got.received,at);
  for(const [k,v] of [['mic','XTAI2'],['exchange','TPEX'],['currency','USD'],['symbol','2330R'],['type','Warrant']])assert.equal(twseEligible({...taipei,[k]:v}),false);
  for(const change of [{source:'provider'},{session_date:'2027-01-02'},{session_date:'2026-02-31'},{close:'0'}, {close:'Infinity'},{close:'1.234567890'},
    {dataset_url:'https://example.test/unknown'}, {is_intraday:true},{reference_checked_at_ms:at+86400000},{received_at_ms:at-60*86400000}])
    assert.throws(()=>parseOfficialClose({...close(),...change},taipei,at));
  for(const [k,v] of [['exchange','TPEX'],['mic_code','XTAI-other'],['symbol','2331'],['currency','USD'],['instrument_type','ETF']])
    assert.throws(()=>parseOfficialClose({...close(),listing:{...close().listing,[k]:v}},taipei,at));
});

test('one node page keeps all source states, units, optional names, clamp and changed epoch',()=>{
  const d=directory();const p=parseNodeDirectory(d,base,at);assert.deepEqual(p.items.map(i=>[i.symbol,i.currency,i.name]),[['A','GBp',''],['B','GBp','']]);assert.equal(p.snapshot,hash);
  const local={...row('EXMPL'),market_provider:'reference',instrument_type:null,currency:null,mic_code:null,reference_source:'User-selected SEC file'};
  const r=parseNodeDirectory({...d,total:1,listings:[local]},base,at).items[0];assert.equal(r.provider,'reference');assert.equal(r.currency,'');assert.equal(r.type,'Type not supplied');
  assert.throws(()=>parseNodeDirectory({...d,total:1,listings:[{...local,market_provider:'twelve'}]},base,at),/complete listing identity/);
  assert.throws(()=>parseNodeDirectory(d,{...base,snapshot:'0'.repeat(64)},at),/changed/);
  const partial={...d,partial:true,stale:true,sources:[{...d.sources[0],state:'stale'},{id:'etf',label:'ETF',state:'unavailable',warning:'Timed out'}]};
  const a=parseNodeDirectory(partial,base,at);assert.equal(a.sources[1].state,'unavailable');assert.equal(a.partial,true);assert.equal(a.stale,true);
  assert.equal(parseNodeDirectory({...d,total:0,listings:[],snapshot_id:null},{...base,page:12},at).total,0);
  for(const patch of [{universe_complete:true},{total:22,page:1},{listings:[row('B'),row('B')]},{listings:[]},{query:'unrelated'},
    {page_size:200},{partial:undefined},{sources:[]},{sources:[{...d.sources[0],retrieved_unix_ms:null}]},{sources:[d.sources[0],d.sources[0]]}])
    assert.throws(()=>parseNodeDirectory({...d,...patch},base,at));
});

test('scoped listing request uses one bounded same-origin page and releases cancellation',async()=>{
  let captured;
  await nodeDirectory({pageSize:2},'http://127.0.0.1:8787',null,async(u,o)=>{captured=[new URL(u),o];return ok(directory());});
  assert.equal(captured[0].pathname,'/api/v1/market/listings');assert.equal(captured[0].searchParams.get('page_size'),'2');assert.equal(captured[1].credentials,'omit'); assert.equal(captured[1].redirect,'error');
  await assert.rejects(nodeDirectory({pageSize:2},'http://127.0.0.1',null,async()=>new Response(null,{status:409})),e=>e.code==='snapshot');
  await assert.rejects(nodeDirectory({pageSize:200},'http://127.0.0.1',null,()=>assert.fail()),/Invalid/);
  const c=new AbortController();c.abort();await assert.rejects(nodeDirectory({},'http://127.0.0.1',c.signal,()=>assert.fail()),/cancelled/i);
  await assert.rejects(nodeDirectory({},'http://bad.example',null,()=>assert.fail()),/HTTPS/);
});

test('TWSE request is separate and exact and never carries browser credentials',async()=>{
  let u;const got=await nodeOfficialClose(taipei,'http://127.0.0.1:8787',null,async(url,o)=>{u=new URL(url);assert.equal(o.credentials,'omit');return ok(close());});
  assert.equal(u.pathname,'/api/v1/market/close');assert.equal(u.searchParams.get('ticker'),'2330');assert.equal(u.searchParams.get('type'),'Common Stock');assert.equal(got.currency,'TWD');
  await assert.rejects(nodeOfficialClose({...taipei,currency:'USD'},'http://127.0.0.1',null,()=>assert.fail()),/only/);
});
