/* Offline tests use genuine bundled public publications, not an asserted global universe. */
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {taiwanVenueIndex,checkTaiwanVenue,needsTaiwanVenue} from '../../apps/candel-site/js/market.mjs';
const root=process.env.CANDEL_VENUE_SOURCE_ROOT||new URL('../../apps/candel-site/open-data/',import.meta.url);
const read=name=>JSON.parse(fs.readFileSync(typeof root==='string'?root+'/'+name:new URL(name,root),'utf8'));
const tw=read('twse-daily-report.json'),tp=read('tpex-venue-evidence.json'),all=read('tpex-complete-codes.json');
const row=(symbol,mic='XTAI',provider='twelve')=>({symbol,mic,provider});
test('withholds every TPEx-only vendor XTAI, including rows without any close, without replacing the price',()=>{
 const x=taiwanVenueIndex(tw,tp,all);
 for(const code of all.codes)if(!x.twse.has(code))assert.throws(()=>checkTaiwanVenue(row(code),x),e=>e.code==='venue_conflict');
 assert.ok(tp.rows.some(r=>r[5]===null));
 for(const code of ['6488','5274','8299'])assert.throws(()=>checkTaiwanVenue(row(code),x),e=>e.message.includes(tp.session_date)&&e.message.includes(code));
 assert.doesNotThrow(()=>checkTaiwanVenue(row('2330'),x));assert.equal(needsTaiwanVenue(row('6488','ROCO')),false);
 assert.equal(needsTaiwanVenue(row('2330','XTAI','open_twse')),false);
});
test('mismatched exchanges, clocks, hashes, columns or duplicate codes cannot authorize any price',()=>{
 for(const delta of [{session_date:'2000-01-01'},{twse_source_sha256:'0'.repeat(64)},{resource_url:tw.resource_url},
  {dataset_url:tw.dataset_url},{row_count:0},{fields:[...tp.fields].reverse()},{attribution:''},
  {rows:[tp.rows[0],tp.rows[0]],row_count:2},{retrieved_at:'2126-01-01T10:00:00Z'}])
  assert.throws(()=>taiwanVenueIndex(tw,{...tp,...delta},all),e=>e.code==='venue_unavailable');
 assert.throws(()=>checkTaiwanVenue(row('6488'),null),e=>e.code==='venue_unavailable');
});

test('all real source codes, legacy casing, overlapping venues and mismatched full-issue editions',()=>{
 const x=taiwanVenueIndex(tw,tp,all);for(const code of ['6488','00679B','00687B','006201','8349A'])for(const mic of ['XTAI','xtai','TwSe'])assert.throws(()=>checkTaiwanVenue(row(code,mic),x),e=>e.code==='venue_conflict'&&e.inDatedSubset===x.publishedSubset.has(code));
 for(const code of ['2330','0050'])assert.doesNotThrow(()=>checkTaiwanVenue(row(code),x));assert.equal(x.tpex.has('00679b'),false);
 assert.throws(()=>checkTaiwanVenue(row('6488'),{...x,twse:new Set([...x.twse,'6488'])}),e=>e.code==='venue_ambiguous');
 for(const delta of [{session_date:'2000-01-01'},{retrieved_at:'2000-01-01T10:00:00Z'},{source_sha256:'0'.repeat(64)},{twse_source_sha256:'1'.repeat(64)},{codes:all.codes.slice(1)},{codes:[...all.codes].reverse()},{source_row_count:5}])
  assert.throws(()=>taiwanVenueIndex(tw,tp,{...all,...delta}),e=>e.code==='venue_unavailable');
});
