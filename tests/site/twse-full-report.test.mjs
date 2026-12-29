import assert from 'node:assert/strict';
import test from 'node:test';
import {readFileSync} from 'node:fs';
import {readBoard,filteredRows} from '../../apps/candel-site/reports/taiwan/board.mjs';
const saved=JSON.parse(readFileSync(new URL('../../apps/candel-site/open-data/twse-daily-report.json',import.meta.url)));
test('every real published code and printed name is searchable; dated report preserves unknowns and IDs',()=>{
  const d=readBoard(saved);
  assert.equal(new Set(d.rows.map(x=>x[0])).size,d.row_count);
  for(const r of d.rows){assert(filteredRows(d,r[0]).includes(r));assert(filteredRows(d,r[1]).includes(r));}
  assert.equal(filteredRows(d,'','priced').length,d.reported_closes);
  assert.equal(filteredRows(d,'','missing').length+d.reported_closes,d.row_count);
  assert.equal(filteredRows(d,'no such record in this exchange edition').length,0);
});
test('wrong clock, missing source and contradictory prices/counts fail rather than yielding invented rows',()=>{
  for(const change of [d=>d.row_count--,d=>d.reported_closes++,d=>d.session_date='2199-12-30',d=>d.session_date='2026-02-31',
    d=>d.resource_url='https://example.invalid',d=>d.rows.push(d.rows[0]),d=>d.source_sha256=null,d=>d.rows[0][7]='1e6',
    d=>{d.rows[0][5]='80';d.rows[0][3]='20';},d=>{d.rows[0][6]='1';d.rows[0][7]='20';}]){
    const altered=structuredClone(saved);change(altered);assert.throws(()=>readBoard(altered));
  }
});

test('distinct dated TPEx scope cannot stand in for the TWSE source or invent a closing observation',()=>{
  const t=JSON.parse(readFileSync(new URL('../../apps/candel-site/open-data/tpex-venue-evidence.json',import.meta.url),'utf8'));
  assert.throws(()=>readBoard(t));
  assert.throws(()=>readBoard(saved,Date.now(),'tpex'));
  assert.equal(readBoard(t,Date.now(),'tpex').rows.length,t.row_count);
  assert.ok(t.row_count <= t.source_row_count);
  assert.equal(t.twse_source_sha256,saved.source_sha256);
  assert.equal(t.session_date,saved.session_date);
  for(const a of [s=>s.twse_source_sha256='wrong',s=>s.source_row_count=1,s=>s.rows[0][0]='0101']){
    const v=structuredClone(t);a(v);assert.throws(()=>readBoard(v,Date.now(),'tpex'));
  }
});
