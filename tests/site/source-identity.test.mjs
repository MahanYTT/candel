/* Isolated test fixtures. No quotes/prices from this file enter the app. */
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {
  defaultCrypto,instrument,history,parseCB,parseTD,readInstrument,notFuture,
  marketTimeLimit,fetchSource,TD,CB,readBoundedText,
} from '../../apps/candel-site/js/market.mjs';
import {parseNodeHistory,nodeHistory} from '../../apps/candel-site/js/node-source.mjs';
const a=instrument('twelve','A&B','Observed Co.','LSE','XLON','United Kingdom','GBp','Common Stock');
const base={symbol:'A&B',exchange:'LSE',mic_code:'XLON',currency:'GBp',instrument_type:'Common Stock'};
const b=(t,c='11.00000001')=>({timestamp_ms:t,open:'10.00',high:'12.01',low:'9',close:c,volume:null});
const t=Date.UTC(2026,1,6);
const node=(changes={})=>({schema_version:1,provider:'Twelve Data',source:'provider',interval:'1day',listing:base,timezone:'UTC',
  exchange_timezone:'Europe/London',timestamp_kind:'session_date',bars:[b(t)],as_of_ms:t,...changes});
const reply=(obj,init={})=>new Response(JSON.stringify(obj),{...init,headers:{'content-type':'application/json',...init.headers}});
const pair={id:'BTC-USD',base_currency:'BTC',quote_currency:'USD',status:'online',trading_disabled:false};
const bad=(code)=>e=>e?.code===code;

test('a pinned base/quote cannot relabel USD as JPY or USDT even if a manually constructed object bypasses restoration',async()=>{
  for(const record of [{...defaultCrypto,currency:'JPY'},{...defaultCrypto,currency:'USDT'},{...defaultCrypto,exchange:'Coinbase futures'},{...defaultCrypto,type:'Perpetual'},
                        {...defaultCrypto,symbol:'BTC-USD-TEMP'},{...defaultCrypto,mic:'XMEX'}]){
    assert.equal(readInstrument(record),null);let n=0;
    await assert.rejects(history(record,'1h','',undefined,async()=>{n++;return reply([])}),bad('identity'));
    assert.equal(n,0);
  }
});
test('candles need a current, coherent authoritative Coinbase product; an error never switches providers or pairs',async()=>{
  for(const record of [{...pair,id:'BTC-GBP'},{...pair,quote_currency:'AUD'},{...pair,base_currency:'BCH'},
                         {...pair,status:'delisted'},{...pair,trading_disabled:true},{...pair,trading_disabled:undefined}]){
    let n=0;await assert.rejects(history(defaultCrypto,'1h','never-send-to-coinbase',undefined,async(u,opt)=>{
      assert.equal(new URL(u).pathname,'/products/BTC-USD');assert.equal(opt.headers.Authorization,undefined);n++;return reply(record);}));
    assert.equal(n,1);
  }
});
test('Coinbase honors the requested UTC window, ignores documented pre-start padding, preserves gaps, exact closes and absent volume',async()=>{
  let endOfHour,oldest,urls=[];
  const series=await history(defaultCrypto,'1h','never-send-to-coinbase',undefined,async(url,opt)=>{
    const u=new URL(url);urls.push(u.pathname);assert.equal(opt.credentials,'omit');
    if(u.pathname==='/products/BTC-USD')return reply(pair);
    const start=Date.parse(u.searchParams.get('start'))/1000,end=Date.parse(u.searchParams.get('end'))/1000;
    endOfHour=Math.floor(end/3600)*3600;oldest=start;assert.equal((endOfHour-start)/3600,239);
    return new Response('['+[endOfHour,start-3600,start].map(v=>'['+[v,'1.00','1.10','1.05','1.0800000000000001','null'].join(',')+']').join(',')+']');
  });
  assert.deepEqual(urls,['/products/BTC-USD','/products/BTC-USD/candles']);
  assert.deepEqual(series.bars.map(x=>x.t),[oldest*1000,endOfHour*1000]);
  assert.equal(series.currency,'USD');assert.equal(series.bars[1].raw.c,'1.0800000000000001');assert.equal(series.bars[0].v,null);
});
test('misaligned, duplicate, malformed and post-window Coinbase bars are not charted',()=>{
  const window={granularity:60,start:1800000,end:1800125},r=(s)=>[s,1,2,1.5,1.5,3];
  for(const rows of [[r(1800001)],[r(1800180)],[r(1800000),r(1800000)],[[1800000,1,2,1.5,1.5,3,'extra']],[r(1800000.1)]])
    assert.throws(()=>parseCB(rows,window));
  assert.throws(()=>parseCB([r(1799940)],window),bad('empty'));
  assert.throws(()=>parseCB(Array(1001).fill(r(1800000)),window),bad('size'));
});
test('session dates use exchange day, not the user desktop zone or always-tomorrow',()=>{
  const now=Date.UTC(2026,10,1,0,1);
  assert.throws(()=>notFuture(Date.UTC(2026,10,2),true,now),bad('integrity'));
  assert.throws(()=>notFuture(Date.UTC(2026,10,1),true,now,'America/New_York'),bad('integrity'));
  assert.equal(notFuture(Date.UTC(2026,10,1),true,now,'Asia/Taipei'),Date.UTC(2026,10,1));
  assert.throws(()=>marketTimeLimit(true,now,'Incorrect/Not_A_Zone'),bad('format'));
  const early=Date.UTC(2026,10,1,9,59),late=Date.UTC(2026,10,1,10,0);
  assert.throws(()=>notFuture(Date.UTC(2026,10,2),true,early),bad('integrity'));
  assert.equal(notFuture(Date.UTC(2026,10,2),true,late),Date.UTC(2026,10,2));
});
test('same-origin wire date means UTC midnight; irregular real trading days survive and neither zeroes nor invented rows are added',()=>{
  for(const date of [t+1,t+19*3600000])assert.throws(()=>parseNodeHistory(node({bars:[b(date)],as_of_ms:date}),a,'1day'),bad('integrity'));
  const older=t-9*86400000;
  const r=parseNodeHistory(node({bars:[b(t),b(older,'10.99')]}),a,'1day');
  assert.deepEqual(r.bars.map(b=>b.t),[older,t]);assert.equal(r.bars[0].v,null);
  assert.equal(r.source,'Twelve Data via this Candel node');assert.equal(r.observationMode,'provider');assert.equal(r.savedAt,null);
  for(const patch of [{listing:{...base,currency:'GBP'}},{listing:{...base,exchange:'EURONEXT'}},{listing:{...base,instrument_type:'ETF'}}]){
    assert.throws(()=>parseNodeHistory(node(patch),a,'1day'),bad('identity'));}
  assert.throws(()=>parseNodeHistory(node({bars:[{...b(t),open:10}]}),a,'1day'),bad('format'));
});
test('cache retrieval is deliberately selected with an exact recorded save clock and provider clock',async()=>{
  const saved=t+18*3600000,hit=node({source:'local_cache',saved_at_ms:saved});
  assert.throws(()=>parseNodeHistory(hit,a,'1day'),bad('identity'));
  assert.throws(()=>parseNodeHistory(node(),a,'1day','cache'),bad('identity'));
  for(const stamp of [null,undefined,t-86400000,Date.now()+86400000,0])assert.throws(()=>parseNodeHistory({...hit,saved_at_ms:stamp},a,'1day','cache'),bad('format'));
  let n=0;
  const r=await nodeHistory(a,'1day','https://node.example',undefined,async(url,opts)=>{
    const u=new URL(url);n++;assert.equal(u.searchParams.get('source'),'cache');assert.equal(u.searchParams.get('currency'),'GBp');
    assert.equal(u.searchParams.get('ticker'),'A&B');assert.equal(opts.mode,'same-origin');assert.equal(opts.credentials,'omit');return reply(hit);
  },{source:'cache'});
  assert.equal(n,1);assert.equal(r.savedAt,saved);assert.equal(r.asOf,t);assert.equal(r.observationMode,'cache');assert.match(r.source,/Saved/);
});
test('large/unparseable/delayed/cancelled or too many node rows do not pollute a chart',async()=>{
  const req=(f,opts,signal)=>nodeHistory(a,'1day','https://node.example',signal,f,opts);
  await assert.rejects(req(()=>reply(node(),{headers:{'content-length':'100000000'}})),bad('size'));
  await assert.rejects(req(()=>new Response(' '.repeat(256*1024+1),{headers:{'content-type':'application/json'}})),bad('size'));
  await assert.rejects(req(()=>new Response('{',{headers:{'content-type':'application/json'}})),bad('format'));
  await assert.rejects(req(()=>reply(node({bars:Array(241).fill(b(t))}))),bad('size'));
  await assert.rejects(req((_u,opt)=>new Promise((_,no)=>opt.signal.addEventListener('abort',()=>no(Error('aborted')),{once:true})),{timeoutMs:8}),bad('timeout'));
  const c=new AbortController();c.abort();let n=0;await assert.rejects(req(()=>{n++},undefined,c.signal),bad('cancelled'));assert.equal(n,0);
  await assert.rejects(req(()=>reply({}, {status:429,headers:{'Retry-After':'172800'}})),e=>e.code==='limited'&&e.retryAt>Date.now()+86400000);
  assert.equal(await readBoundedText(new Response('abcd',{headers:{'content-length':'4'}}),4),'abcd');
  await assert.rejects(readBoundedText(new Response(Uint8Array.from([0xc3,0x28])),200),bad('format'));
});
test('Twelve Data keeps reported null volume and respects local candle dates, row bound and whole-minute opens without imposing UTC equity-hour alignment',()=>{
  const meta={...base,type:base.instrument_type,interval:'1h',exchange_timezone:'Europe/London'};
  const row={datetime:'2026-02-06 09:30:00',open:'9.0',high:'10',low:'8',close:'9.10',volume:null};
  assert.equal(parseTD({meta,values:[row]},a,'1h').bars[0].v,null);
  assert.throws(()=>parseTD({meta,values:[{...row,datetime:'2026-02-06 09:30:29'}]},a,'1h'),bad('integrity'));
  assert.throws(()=>parseTD({meta,values:Array(241).fill(row)},a,'1h'),bad('size'));
});
test('a 503 with Retry-After retains its service type without repeated requests or ignoring multi-day provider limits',async()=>{
  let count=0;const get=()=>fetchSource(TD,{fetcher:async()=>{count++;return reply({}, {status:503,headers:{'Retry-After':'172800'}});}});
  for(let i=0;i<2;i++)await assert.rejects(get(),e=>e.code==='service'&&e.retryAt>Date.now()+24*3600000);
  assert.equal(count,1);
});

test('lower-case native venue suffixes are an exact price identity, not a search normalization',()=>{
  const listing=instrument('twelve','1AAPLm','Test only','Cboe Europe','BCXE','Netherlands','EUR','Common Stock');
  const meta={symbol:'1AAPLm',exchange:'Cboe Europe',mic_code:'BCXE',currency:'EUR',type:'Common Stock',interval:'1day'};
  const values=[{datetime:'2026-02-06',open:'10',high:'12.01',low:'9',close:'11',volume:null}];
  assert.equal(parseTD({meta,values},listing,'1day').currency,'EUR');
  const fromNode={...meta,instrument_type:meta.type};
  assert.equal(parseNodeHistory(node({listing:fromNode}),listing,'1day').currency,'EUR');
  for(const ticker of ['1AAPLM','1aaplm','1AAPLm ']){
    assert.throws(()=>parseTD({meta:{...meta,symbol:ticker},values},listing,'1day'),bad('identity'));
    assert.throws(()=>parseNodeHistory(node({listing:{...fromNode,symbol:ticker}}),listing,'1day'),bad('identity'));
  }
});
