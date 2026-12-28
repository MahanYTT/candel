/* Independent packaging/interop checks. Run with CANDEL_CLI_BIN pointing to the
 * actual built production CLI. No requests, fixtures or example contracts run in the app. */
import assert from 'node:assert/strict';
import {test,after} from 'node:test';
import {mkdtempSync,writeFileSync,rmSync,statSync} from 'node:fs';
import {resolve,join} from 'node:path';import {tmpdir} from 'node:os';
import {spawnSync} from 'node:child_process';
import {instrument,history} from '../../apps/candel-site/js/market.mjs';
import {parseLocal,csvOf} from '../../apps/candel-site/js/import.mjs';
const binary=process.env.CANDEL_CLI_BIN;
assert.ok(binary&&statSync(resolve(binary)).isFile(),'Set CANDEL_CLI_BIN to the compiled candel/candel.exe (not the daemon or simulation lab).');
const dir=mkdtempSync(join(tmpdir(),'candel-chart-export-'));after(()=>rmSync(dir,{recursive:true,force:true}));
function cli(csv,label) {
  const input=join(dir,'local-bars.csv');
  writeFileSync(input,csv,{encoding:'utf8',mode:0o600});
  const args=['inspect','--csv',input,'--json'];if(label)args.push('--symbol',label);
  const r=spawnSync(resolve(binary),args,{encoding:'utf8',windowsHide:true,timeout:10e3});
  assert.equal(r.error,undefined);return r;
}
function read(csv,label){const out=cli(csv,label);assert.equal(out.status,0,out.stderr);return JSON.parse(out.stdout);}
function rejected(csv){const out=cli(csv);assert.notEqual(out.status,0);assert(out.stderr.trim());assert.equal(out.stdout,'','no partial market figures on rejection');}
const usd=instrument('twelve','TST','QA original','Example Exchange','XQAA','Example','USD','Common Stock');
const meta={symbol:'TST',exchange:'Example Exchange',mic_code:'XQAA',type:'Common Stock',currency:'USD',interval:'1day',exchange_timezone:'America/New_York'};
const values=[{datetime:'2026-02-02',open:'90071992.54740992',high:'90071992.54740994',low:'90071992.54740990',close:'90071992.54740993',volume:'7'},
              {datetime:'1963-04-04',open:'1.00000001',high:'2',low:'0.00000001',close:'1.21',volume:'0'}];
test('provider → real browser history → CSV → release CLI preserves out-of-range IEEE units, pre-epoch session labels and missing identity',async()=>{
  let calls=0;
  const source=await history(usd,'1day','never-a-provider-key',undefined,async(url,init)=>{
    ++calls;const u=new URL(url);
    assert.equal(u.pathname,'/time_series');assert.equal(u.searchParams.has('apikey'),false);
    assert.deepEqual(['mic_code','interval','adjust','type'].map(k=>u.searchParams.get(k)),['XQAA','1day','none','Common Stock']);
    assert(init.headers.Authorization);return new Response(JSON.stringify({meta,values}),{headers:{'Content-Type':'application/json'}});
  });
  assert.equal(calls,1);const csv=csvOf(source),out=read(csv);
  assert.match(csv,/^Date,Open,High,Low,Close,Volume\r?\n/);
  assert.equal(out.bars,2);assert.equal(out.time_basis,'exchange_session_date');
  assert.equal(out.first_timestamp_ns,String(BigInt(Date.UTC(1963,3,4))*1000000n));
  assert.equal(out.last_timestamp_ns,String(BigInt(Date.UTC(2026,1,2))*1000000n));
  assert.equal(out.last_close,values[0].close);assert.equal(out.highest_high,values[0].high);assert.equal(out.lowest_low,values[1].low);
  assert.equal(out.source,'local_csv');assert.equal(out.live,false);assert.equal(out.currency,null);assert.equal(out.symbol_verified,false);
  assert.equal(parseLocal(csv).bars[1].raw.c,values[0].close);
});
test('offset local input, DST fallback pair and millisecond remainder survive portable RFC3339/Unix-ms export',()=>{
  const text='timestamp,open,high,low,close,volume\n1969-12-31T23:59:59.999Z,1,2,.5,1.2,0\n2024-11-03T01:30:00.123-05:00,1,2,.5,1.12345678,8\n2024-11-03T01:30:00.123-04:00,1,2,.5,1.12345677,7\n';
  const csv=csvOf(parseLocal(text));assert.match(csv,/^timestamp_ms,open,high,low,close,volume\r?\n-1,/);
  const round=read(csv,'UNVERIFIED:LOCAL');assert.equal(round.bars,3); assert.equal(round.first_timestamp_ns,'-1000000');
  assert.equal(round.last_timestamp_ns,String(BigInt(Date.parse('2024-11-03T06:30:00.123Z'))*1000000n));
  assert.equal(round.last_close,'1.12345678');assert.equal(round.time_basis,'unix_instant');assert.equal(round.symbol_verified,false);
  assert.equal(csvOf(parseLocal(csv)),csv);
});
test('absence of volume is not zero; a surface which requires volume refuses incomplete input',()=>{
  const s=parseLocal('Date,Open,High,Low,Close,Volume\n2024-07-12,1,2,.5,1.00000001,\n');
  assert.equal(s.bars[0].v,null);const csv=csvOf(s);assert.match(csv,/1\.00000001,\r?\n$/);rejected(csv);
  const observed=csv.replace(/,\r\n$/,',0\r\n');
  assert.equal(parseLocal(observed).bars[0].v,0);assert.equal(read(observed).last_close,'1.00000001');
});
test('more precision than the native fixed-point storage is rejected, never rounded into a different observed price',()=>{
  const input='date,open,high,low,close,volume\n2024-04-11,1,2,.5,1.000000001,3\n';
  const series=parseLocal(input);assert.equal(series.bars[0].raw.c,'1.000000001');rejected(csvOf(series));
});
test('future bars, impossible OHLC, date/instant mixing and duplicate timestamps do not become history',()=>{
  for(const rows of ['2099-12-31,1,2,1,2,1','2024-01-03,3,2,1,2,1','2024-01-03,1,2,1,2,1\n2024-01-03,1,2,1,2,2','2024-01-03,1,2,1,2,1\n2024-01-03T12:00:00Z,1,2,1,2,2']){
    const input='timestamp,open,high,low,close,volume\n'+rows+'\n';
    assert.throws(()=>parseLocal(input));rejected(input);
  }
});
