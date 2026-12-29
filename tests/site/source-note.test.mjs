/* Observed dataset/linkage checks. Only the shipped TWSE asset is financial source data;
 * local, TD and spot records below are explicitly synthetic contract fixtures, never shipped prices. */
import assert from 'node:assert/strict';import {test} from 'node:test';
import {createHash,webcrypto} from 'node:crypto';import {readFileSync} from 'node:fs';
import {csvOf,observationNote,parseLocal} from '../../apps/candel-site/js/import.mjs';
import {parseOpenReport,chartFromOpen} from '../../apps/candel-site/js/open-observations.mjs';
import {defaultCrypto,instrument,parseTD,history} from '../../apps/candel-site/js/market.mjs';
const dataset=JSON.parse(readFileSync(new URL('../../apps/candel-site/open-data/twse-observations.json',import.meta.url),'utf8'));
const report=parseOpenReport(dataset,Date.parse(dataset.generated_at)+60000),sha=s=>createHash('sha256').update(s).digest('hex');
test('genuine TWSE stock sidecar attributes only source editions present in the numerical CSV and describes its exact bytes',async()=>{
  for(const listing of report.listings){
    const {item,series}=chartFromOpen(report,listing.item.symbol);
    for(const limit of [1,series.bars.length]){
      const view={...series,bars:series.bars.slice(0,limit)},n=await observationNote(view,item,'4h',{replay:limit===1},webcrypto);
      const csv=csvOf(view),raw=dataset.listings.find(l=>l.symbol===item.symbol);
      assert.equal(n.csv_sha256,sha(csv));assert.equal(n.csv_bytes,Buffer.byteLength(csv));assert.equal(n.live_quote,false);
      assert.equal(n.time_basis,'exchange_session_date');assert.equal(n.first_time,raw.sessions[0].date);
      assert.equal(n.provenance.venue,'XTAI');assert.equal(n.provenance.venue_figi,raw.venue_figi);assert.equal(n.provenance.currency,'TWD');
      assert.equal(n.provenance.source_url,dataset.dataset_url);assert.equal(n.provenance.license_url,dataset.license_url);
      assert.equal(n.provenance.provider_interval,'published_daily_sessions');
      assert.deepEqual(n.provenance.included_source_reports,raw.sessions.slice(0,limit).map(r=>({session_date:r.date,retrieved_at_utc:new Date(r.retrieved_at).toISOString(),source_url:r.resource_url})));
    }
  }
});
test('local note does not leak filename/host/pin identity, invent an interval or call dates verified',async()=>{
  const privateName='PRIVATE-notes--not-shared.csv',s=parseLocal('Date,open,high,low,close,volume\n1960-05-01,1,2,1,2,\n1960-05-02,1,2,1,1,0',privateName);
  const local=instrument('csv','Local CSV',privateName,'File','','','','Local OHLC');
  const n=await observationNote(s,local,'1day',{replay:false},webcrypto);
  assert(!JSON.stringify(n).includes('PRIVATE'));assert.equal(n.provenance.ticker,null);assert.equal(n.provenance.currency,null);
  assert.equal(n.provenance.venue,null);assert.equal(n.provenance.provider_interval,null);assert.equal(n.provenance.identity_verified,false);
  assert.equal(n.scope,'all_loaded_observations');assert.equal(n.missing_volume,1);assert.equal(n.time_basis,'supplied_calendar_date');
  assert.equal(n.first_time,'1960-05-01');assert.equal(n.last_time,'1960-05-02');
  const tiny=parseLocal('timestamp_ns,open,high,low,close,volume\n-1,1,2,1,2,\n1,1,2,1,1,0');
  const x=await observationNote({...tiny,bars:tiny.bars.slice(0,1)},local,'1month',{replay:true},webcrypto);
  assert.equal(x.time_column,'timestamp_ns');assert.equal(x.first_time,'-1');assert.equal(x.last_time,'-1');assert.equal(x.scope,'through_replay_cursor');
});
test('source note retains source-specific case-sensitive currency, snapshot semantics and never a node URL or secret',async()=>{
  const share=instrument('twelve','A','QA listed','LSE','XLON','UK','GBp','Common Stock'),meta={symbol:'A',exchange:'LSE',mic_code:'XLON',currency:'GBp',type:'Common Stock',exchange_timezone:'Europe/London',interval:'1day'};
  const s=parseTD({meta,values:[{datetime:'2024-02-13',open:'1',high:'3',low:'1',close:'2.0',volume:'0'}]},share,'1day');
  const n=await observationNote({...s,source:'Saved Twelve Data history on this Candel node',observationMode:'cache',savedAt:s.fetchedAt-100,
    unusedPrivateRequest:'http://localhost/private-sensitive?apikey=not-a-real-key'},share,'1day',{},webcrypto);
  assert.equal(n.provenance.saved_node_snapshot,true);assert.equal(n.provenance.snapshot_saved_at_utc,new Date(s.fetchedAt-100).toISOString());
  assert.equal(n.provenance.provider_interval,'1day');assert.equal(n.provenance.currency,'GBp');assert(!JSON.stringify(n).includes('private-sensitive'));
  await assert.rejects(observationNote(s,{...share,currency:'GBP'},'1day',{},webcrypto),/unit/);
  const other=instrument('twelve','B','QA other','LSE','XLON','UK','GBp','Common Stock');
  await assert.rejects(observationNote(s,other,'1day',{},webcrypto),/source or interval/);
  const coin=await history(defaultCrypto,'1h','',undefined,async url=>{
    const u=new URL(url),wire=u.searchParams.get('end'),end=/^\d+$/.test(wire)?Number(wire):Date.parse(wire)/1000;
    return new Response(JSON.stringify(u.pathname.endsWith('/candles')?
      [[Math.floor(end/3600)*3600-3600,1,3,1,2,0]]:{id:'BTC-USD',base_currency:'BTC',quote_currency:'USD',status:'online',trading_disabled:false}));
  });
  const cn=await observationNote(coin,defaultCrypto,'1h',{},webcrypto);assert.equal(cn.provenance.venue,'Coinbase Exchange');assert.equal(cn.provenance.ticker,'BTC-USD');
  await assert.rejects(observationNote(coin,defaultCrypto,'4h',{},webcrypto),/interval/);
});
test('no SHA support or mismatch never produces an unattributed verified-sidecar claim; numeric CSV remains available',async()=>{
  const {item,series}=chartFromOpen(report,report.listings[0].item.symbol);
  await assert.rejects(observationNote(series,item,'1day',{},{}),/secure browser/);
  await assert.rejects(observationNote({...series,bars:[{...series.bars[0]}]},item,'1day',{},webcrypto),/does not match/);
  assert.ok(csvOf(series).startsWith('Date,Open,High,Low,Close,Volume'));
});
