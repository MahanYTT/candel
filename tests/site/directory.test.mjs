/* Test-only directory/worker fixtures. The public desk does not import these. */
import test from 'node:test';
import assert from 'node:assert/strict';
import {parseQuery,unpackDirectory,prepareDirectory,searchDirectory,browseDirectory,parseSuggestions,suggestions,parseRows,filterPairs} from '../../apps/candel-site/js/catalog.mjs';
import {createDirectoryWorker,FRESH_MS,MAX_STALE_MS} from '../../apps/candel-site/js/catalog-worker.mjs';

const H='symbol;name;currency;exchange;mic_code;country;type\n',E='symbol;name;currency;exchange;mic_code;country\n';
const stocks=H+
'ASML;ASML;USD;NASDAQ;XNGS;US;Depositary Receipt\nASML;ASML;EUR;Euronext;XAMS;NL;Common Stock\n'+
'BRK.B;Berkshire B;USD;NYSE;XNYS;US;Common Stock\nBRKB;Different;USD;NYSE;XNYS;US;Common Stock\n'+
'0700;Tencent;HKD;HKEX;XHKG;HK;Common Stock\n700;Other;HKD;HKEX;XHKG;HK;Common Stock\n'+
'M&M;Mahindra;INR;NSE;XNSE;IN;Common Stock\nMM;Different;INR;NSE;XNSE;IN;Common Stock\n'+
'VOD;Vodafone;GBp;LSE;XLON;UK;Common Stock\n1401@F;Japanese listing;JPY;JPX;XJPX;JP;Common Stock\n'+
'GLE;Société Générale;EUR;Euronext;XPAR;FR;Common Stock\nNONAME;;ZAc;JSE;XJSE;ZA;Common Stock\n'+
'WRNT;Exposure warrant;EUR;NYSE;XNYS;US;Warrant\nBAD;Missing identity;EUR;NYSE;;US;Common Stock\n'+
'ABCD;Nearby false match;USD;NYSE;XNYS;US;Common Stock\n!otc/ZZ;Provider spelling;USD;NYSE;XNYS;US;Common Stock\n';
const etf=E+'BASE B;Class B fund;CAD;TSX;XTSE;CA\n';
const together=()=>prepareDirectory([unpackDirectory(stocks,'stocks'),unpackDirectory(etf,'etf')]);

test('source-verified qualified inputs support uppercase/lowercase, subunits, punctuation and segment MICs',()=>{
  const v=together();
  for(const [q,venue,code,unit] of [
    ['ASML.AS','XAMS','ASML','EUR'],['ASML@XNAS','XNGS','ASML','USD'],['XNYS:BRK-B','XNYS','BRK.B','USD'],
    ['0700.hk','XHKG','0700','HKD'],['M&M.NS','XNSE','M&M','INR'],['VOD.L','XLON','VOD','GBp'],
    ['1401@F','XJPX','1401@F','JPY'],['1401@F@XJPX','XJPX','1401@F','JPY'],['XJPX:1401@F','XJPX','1401@F','JPY'],
    ['XTSE:BASE B','XTSE','BASE B','CAD'],['NYSE:!otc/ZZ','XNYS','!otc/ZZ','USD']
  ]){
    const r=searchDirectory(v,q);assert.equal(r.total,1,q);assert.deepEqual([r.items[0].mic,r.items[0].symbol,r.items[0].currency],[venue,code,unit]);
  }
  assert.equal(searchDirectory(v,'NYSE:ABC').total,0);
  assert.equal(searchDirectory(v,'ABC@XNYS').total,0);
  assert.equal(searchDirectory(v,'XXX.HK').total,0);
  assert.equal(searchDirectory(v,'societe generale').items[0].name,'Société Générale');
});
test('incomplete name is not a missing stock; missing identity and non-stocks are counted separately',()=>{
  const g=unpackDirectory(stocks,'stocks'),view=prepareDirectory([g]);
  assert.equal(g.rawRows,16);assert.equal(g.rows.length,14);assert.equal(g.excluded,1);assert.equal(g.skipped,1);
  const x=searchDirectory(view,'NONAME').items[0];assert.equal(x.name,'');assert.equal(x.currency,'ZAc');
  assert.equal(searchDirectory(view,'BAD').unresolved,1);assert.equal(searchDirectory(view,'BAD').total,0);
  assert.equal(searchDirectory(view,'FAKE').unresolved,0);assert.equal(searchDirectory(view,'WRNT').total,0);
  assert.deepEqual(filterPairs([],''),[]);
});
test('bookmark identity conflicts are quarantined; complete different quote units are not merged',()=>{
  const g=unpackDirectory(H+'AAA;Issuer;GBp;LSE;XLON;UK;Common Stock\nAAA;Issuer;GBp;LSE;XLON;UK;Common Stock\nAAA;Issuer;GBP;LSE;XLON;UK;Common Stock\nZZ;One;EUR;Euronext;XAMS;NL;Common Stock\nZZ;Different;EUR;Euronext;XAMS;NL;Common Stock\n','stocks');
  const v=prepareDirectory([g]),r=searchDirectory(v,'AAA@XLON');
  assert.equal(r.total,2);assert.equal(r.duplicates,1);assert.deepEqual(new Set(r.items.map(i=>i.currency)),new Set(['GBp','GBP']));
  assert.equal(searchDirectory(v,'ZZ').items.length,0);assert.equal(searchDirectory(v,'ZZ').unresolved,2);
});
test('stable typed pages never fake a result, overlap, overflow or refetch',()=>{
  const v=together(),p=browseDirectory(v,'all',0,4);let ids=[];
  for(let page=0;page<Math.ceil(p.total/4);page++)ids.push(...browseDirectory(v,'all',page,4).items.map(x=>x.id));
  assert.equal(new Set(ids).size,p.total);assert.equal(ids.length,p.total);
  assert.equal(browseDirectory(v,'all',Number.MAX_SAFE_INTEGER,4).page,Math.ceil(p.total/4)-1);
  assert.equal(browseDirectory(v,'all',0,1e9).pageSize,100);
  assert.equal(browseDirectory(v,'etfs').total,1);assert.equal(browseDirectory(v,'stocks').total,14);
  assert.equal(searchDirectory(v,'BASE',0,30,'stocks').total,0);
  assert.equal(parseQuery('NASDAQ:BRK.B').term,'BRK.B');
  for(const q of ['','NYSE:','A::B','@XNAS','A@','@@','\x01'])assert.throws(()=>parseQuery(q));
});
test('qualified quick suggestions use exact tickers and member venue, never a neighbor returned by search',async()=>{
  let calls=0;
  const fetcher=async url=>{
    calls++;const u=new URL(url);assert.equal(u.searchParams.get('symbol'),'BRK-B');assert.equal(u.searchParams.has('apikey'),false);
    return new Response(JSON.stringify({data:[
      {symbol:'BRK-BX',instrument_name:'Neighbor',exchange:'NYSE',mic_code:'XNYS',currency:'USD',instrument_type:'Common Stock'},
      {symbol:'BRK.B',instrument_name:'Actual B',exchange:'NYSE',mic_code:'XNYS',currency:'USD',instrument_type:'Common Stock'},
      {symbol:'BRK.B',instrument_name:'Wrong venue',exchange:'TSX',mic_code:'XTSE',currency:'CAD',instrument_type:'Common Stock'},
      {symbol:'BRK.B',instrument_name:'Derivative',exchange:'NYSE',mic_code:'XNYS',currency:'USD',instrument_type:'Warrant'}
    ],status:'ok'}));};
  const r=await suggestions('NYSE:BRK-B',{fetcher});assert.equal(calls,1);assert.equal(r.items.length,1);assert.equal(r.items[0].symbol,'BRK.B');
  assert.throws(()=>parseSuggestions({data:[{symbol:'ABC',instrument_type:'Common Stock',currency:'USD',exchange:'NYSE'}]}),e=>e.code==='integrity');
});
test('CSV structure, bounded payload and upstream errors are not mistaken for zero listings',()=>{
  assert.deepEqual(parseRows('a;b\r\n"x;x";"line1\nline2 ""q"""\r\n',';'),[['a','b'],['x;x','line1\nline2 "q"']]);
  assert.throws(()=>unpackDirectory(H+'A;too few','stocks'),/wrong number/);
  assert.throws(()=>unpackDirectory('{"status":"error","code":429,"message":"provider-secret"}','stocks',1000),e=>e.code==='limited'&&e.retryAt>1000&&!e.message.includes('provider-secret'));
  assert.throws(()=>unpackDirectory('{"data":[]}','stocks'),/Expected/);
});
test('worker stays offline until explicit load and pages locally; old metadata is visibly stale then expires',async()=>{
  let calls=0,clock=1_800_000_000_000;const out=[];
  const h=createDirectoryWorker({now:()=>clock,post:m=>out.push(m),fetcher:async u=>{calls++;return new Response(u.includes('/stocks?')?stocks:etf);}});
  await h({type:'browse',id:1});assert.equal(calls,0);assert.equal(out.at(-1).type,'error');
  await Promise.all([h({type:'load',id:2}),h({type:'load',id:3})]);assert.equal(calls,2);
  await h({type:'browse',id:4,filter:'etfs',pageSize:2});assert.equal(out.at(-1).items[0].symbol,'BASE B');assert.equal(out.at(-1).partial,false);
  await h({type:'query',id:5,query:'VOD.L'});assert.equal(out.at(-1).items[0].currency,'GBp');assert.equal(calls,2);
  clock+=FRESH_MS;await h({type:'query',id:6,query:'VOD.L'});assert.equal(out.at(-1).stale,true);
  clock+=MAX_STALE_MS;await h({type:'query',id:7,query:'VOD.L'});assert.equal(out.at(-1).type,'error');assert.equal(out.at(-1).expired.length,2);assert.equal(calls,2);
});
test('a failed source reports partial usable scope, and JSON 429 in a CSV response obeys backoff',async()=>{
  const out=[];let calls=0,clock=Date.now();
  const h=createDirectoryWorker({now:()=>clock,post:m=>out.push(m),fetcher:async u=>{calls++;return new Response(u.includes('/stocks?')?stocks:'{"status":"error","code":429}');}});
  await h({type:'load',id:1});assert.equal(calls,2);
  await h({type:'query',id:2,query:'NOT_FOUND'});const partial=out.at(-1);assert.equal(partial.type,'result');assert.equal(partial.total,0);assert.equal(partial.partial,true);assert.equal(partial.loaded[0].kind,'stocks');assert(partial.failed.some(e=>e.kind==='etf'&&e.code==='limited'));
  await h({type:'load',id:3,force:true});assert.equal(calls,2);
});

test('regional input aliases do not claim a sibling segment or silently select an ambiguous HK counter',()=>{
  const stock=unpackDirectory(H+'88E;London AIM listing;GBp;LSE;AIMX;UK;Common Stock\n0700;HK 700;HKD;HKEX;XHKG;HK;Common Stock\n80700;Separate counter;CNY;HKEX;XHKG;HK;Common Stock\n247540;KRX reporter;KRW;KRX;XKRX;KR;Common Stock\n6488;TWSE reporter;TWD;TWSE;XTAI;TW;Common Stock\n','stocks');
  const v=prepareDirectory([stock,unpackDirectory(etf,'etf')]);
  assert.equal(searchDirectory(v,'88E.L').items[0].mic,'AIMX');assert.equal(searchDirectory(v,'XLON:88E').total,0);
  for(const q of ['00700.HK','HKEX:700']){
    const r=searchDirectory(v,q);assert.equal(r.total,1);assert.equal(r.items[0].symbol,'0700');assert.match(r.warning,/written 0700/);
  }
  assert.equal(searchDirectory(v,'0700.HK').warning,null);
  assert.equal(searchDirectory(v,'XJPX:00700').total,0);
  assert.equal(searchDirectory(v,'80700.HK').items[0].currency,'CNY');
  const amb=searchDirectory(together(),'00700.HK');assert.equal(amb.total,0);assert.match(amb.warning,/ambiguous/);
  const partial=searchDirectory(prepareDirectory([stock]),'00700.HK');assert.equal(partial.total,0);assert.match(partial.warning,/XHKG:0700/);
  for(const [q,reported] of [['247540.KQ','XKRX:247540'],['6488.TWO','XTAI:6488']]){
    const r=searchDirectory(v,q);assert.equal(r.total,0);assert.ok(r.warning.includes(reported));
    assert.equal(searchDirectory(v,reported).total,1);
  }
  assert.match(searchDirectory(v,'247540.KS').warning,/independently confirm/);
  // Same venue and ticker but not a segment-qualified query.
  assert.equal(searchDirectory(v,'XKRX:247540').warning,null);
});
