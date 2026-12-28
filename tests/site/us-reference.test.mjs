import test from 'node:test';
import assert from 'node:assert/strict';
import {parseUsReference} from '../../apps/candel-site/js/us-reference.mjs';
const a='Symbol|Security Name|Market Category|Test Issue|Financial Status|Round Lot Size|ETF|NextShares';
const b='ACT Symbol|Security Name|Exchange|CQS Symbol|ETF|Round Lot Size|Test Issue|NASDAQ Symbol';
const f='File Creation Time: 0229202419:59|||||||';
test('All/Stocks/ETF records retain exact source symbol, segment, aliases, names and no currency',()=>{
 const r=parseUsReference([b,'QA$B|QA Holdings preferred stock|F|QApB|N|100|N|QA-B','QM|QA Ordinary Shares|N|QM|N|100|N|QM','QT|QA Index Trust|P|QT|Y|100|N|QT','TEST|Test Common Stock|A|TEST|N|100|Y|TEST','XX|Unknown future segment|T|XX|N|100|N|XX',f].join('\r\n'));
 assert.equal(r.createdLocal,'2024-02-29 19:59'); assert.equal(r.excludedTest,1);assert.equal(r.unmapped,1);assert.equal(r.rawRows,5);
 assert.deepEqual(r.rows.map(x=>[x.mic,x.symbol,x.kind,x.currency,x.provider]),[['TXSE','QA$B','unclassified',null,'reference'],['XNYS','QM','stock',null,'reference'],['ARCX','QT','etf',null,'reference']]);
 assert.deepEqual(r.rows[0].aliases,['QA-B','QApB']);
});
test('withholds conflicting identities, skips test issues and does not invent an instrument class',()=>{
 const r=parseUsReference([a,'QA|QA Common Stock|Q|N|N|100|N|N','QA|Conflicting owner|Q|N|N|100|N|N','QA|Conflicting owner|Q|N|N|100|N|N','QAT|QA Warrant in Common Stock|S|N|N|100|N|N','QF|QA ETF|G|N|N|100|Y|N','OK|QA ADR ordinary shares|Q|N|N|100|N|N','SKIP|Testing|Q|Y|N|100|N|N',f].join('\n'));
 assert.equal(r.conflicts,1);assert.equal(r.excludedTest,1);assert.equal(r.rows.length,3); assert.ok(!r.rows.some(x=>x.symbol==='QA'));
 assert.deepEqual(r.rows.map(x=>[x.symbol,x.mic,x.kind]),[['OK','XNGS','stock'],['QAT','XNCM','unclassified'],['QF','XNMS','etf']]);
});
test('rejects partial, over-limit, impossible dates and all-test files before replacing the caller’s previous index',()=>{
 const base=[a,'QA|QA Common Stock|Q|N|N|100|N|N',f].join('\n');for(const s of [base.replace(f,''),base.replace('02292024','02292023'),base.replace('19:59','24:01'),base.replace('Q|N|N','Q|Y|N'),base.replace(f,f+'other'),base.replace('QA Common','QA\u202eCommon'),'p'.repeat(8388609)]) assert.throws(()=>parseUsReference(s));
});
