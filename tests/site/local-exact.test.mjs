/* Candel. Explicit interoperability fixtures only. No provider data, private files, or requests. */
import test from 'node:test';
import assert from 'node:assert/strict';
import {parseLocal,csvOf} from '../../apps/candel-site/js/import.mjs';
import {stamp,marketTimeLimit} from '../../apps/candel-site/js/market.mjs';
const prefix='open,high,low,close,volume';
const row=(time,vol='')=>[time,'1.00000001','2','.5','1.01000000',vol].join(',');
const file=(clock,items)=>clock+','+prefix+'\n'+items.map(([t,v])=>row(t,v)).join('\n')+'\n';
test('exact signed Unix units: sub-millisecond twins, pre-epoch floor, blank vs actual zero; no invented series currency',()=>{
  const text=file('timestamp_ns',[['1','0'],['-1',''],['0',' '],['+1000000','4']]);
  const s=parseLocal(text,'QA timing fixture.csv');
  assert.equal(s.currency,'');assert.equal(s.dateOnly,false);
  assert.deepEqual(s.bars.map(b=>b.timestampNs),['-1','0','1','1000000']);
  assert.deepEqual(s.bars.map(b=>b.t),[-1,0,0,1]);
  assert.deepEqual(s.bars.map(b=>b.raw.v),[null,null,'0','4']);
  assert.deepEqual(s.bars.map(b=>stamp(s,b)),['1969-12-31 23:59:59.999999999 UTC','1970-01-01 00:00:00.000000000 UTC','1970-01-01 00:00:00.000000001 UTC','1970-01-01 00:00:00.001000000 UTC']);
  const csv=csvOf(s);assert.match(csv,/^timestamp_ns,/);assert.deepEqual(parseLocal(csv).bars,s.bars);assert.equal(csvOf(parseLocal(csv)),csv);
});
test('explicit seconds, milliseconds, microseconds and signed 64-bit nanoseconds use the stated scale',()=>{
  for(const [clock,input,ns] of [['timestamp_s','-1','-1000000000'],['timestamp_ms','-1','-1000000'],['timestamp_us','-1','-1000'],['timestamp_ns','-9223372036854775808','-9223372036854775808']]){
    const s=parseLocal(file(clock,[[input,'0']]));assert.equal(s.bars[0].timestampNs,ns);
    assert.deepEqual(parseLocal(csvOf(s)).bars,s.bars);
  }
  for(const [clock,t] of [['timestamp_ns','-9223372036854775809'],['timestamp_ns','9223372036854775808'],['timestamp_us','1.01'],['timestamp_ns','2000-01-01T00:00:00Z'],['timestamp','1000000000']])assert.throws(()=>parseLocal(file(clock,[[t,'1']])));
});
test('UTC offset nanoseconds and same-clock DST fall-back rows round-trip distinct, same instant aliases rejected',()=>{
  const a='2024-11-03T01:30:00.000000001-04:00',b='2024-11-03T01:30:00.000000002-04:00',c='2024-11-03T01:30:00.000000001-05:00';
  const s=parseLocal(file('datetime',[[c,''],[b,'0'],[a,'1']]));
  assert.deepEqual(s.bars.map(v=>stamp(s,v)),['2024-11-03 05:30:00.000000001 UTC','2024-11-03 05:30:00.000000002 UTC','2024-11-03 06:30:00.000000001 UTC']);
  assert.deepEqual(parseLocal(csvOf(s)).bars,s.bars);
  assert.throws(()=>parseLocal(file('datetime',[[a,''],['2024-11-03T05:30:00.000000001Z','0']])),/duplicate/);
  const padded=parseLocal(file('datetime',[['2024-11-03T01:30:00.123000000-04:00','']]));
  assert.equal(padded.timestampPrecision,'ns');assert.match(csvOf(padded),/^timestamp_ns,/);
});
test('invalid ISO offsets, missing zones, impossible dates, leap seconds, excess precision never become observed bars',()=>{
  assert.throws(()=>parseLocal(file('Date',[['1964-01-02T13:29:00+02:00','0']])),/calendar date for Date/);
  for(const t of ['2024-01-01T10:00:00','2024-02-31T12:00:00-03:00','2024-01-01T00:60:00Z','2016-12-31T23:59:60Z','2024-01-01T10:00:00.0000000001Z','2024-01-01T10:00:00+24:00','2024-01-01T10:00:00+02:61'])assert.throws(()=>parseLocal(file('datetime',[[t,'0']])),undefined,t);
});
test('session dates remain calendar labels while intraday inputs/exact fractions stay bounded to the instant cap',()=>{
  const now=Date.UTC(2026,0,2,12),when=()=>now,prev=Date.now;Date.now=when;
  try {
    const current=parseLocal(file('date',[['2026-01-03','0']]));assert.equal(stamp(current,current.bars[0]),'2026-01-03');
    const due=BigInt(marketTimeLimit(false,now))*1000000n;
    assert.equal(parseLocal(file('timestamp_ns',[[String(due),'0']])).bars[0].timestampNs,String(due));
    assert.throws(()=>parseLocal(file('timestamp_ns',[[String(due+1n),'0']])));assert.throws(()=>parseLocal(file('date',[['2026-01-04','0']])));
  }finally{Date.now=prev;}
});
