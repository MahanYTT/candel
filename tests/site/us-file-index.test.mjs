import test from 'node:test';
import assert from 'node:assert/strict';
import {LocalUsDirectory} from '../../apps/candel-site/js/us-file-index.mjs';
import {readInstrument,priceable,canFrame} from '../../apps/candel-site/js/market.mjs';
const a='Symbol|Security Name|Market Category|Test Issue|Financial Status|Round Lot Size|ETF|NextShares';
const b='ACT Symbol|Security Name|Exchange|CQS Symbol|ETF|Round Lot Size|Test Issue|NASDAQ Symbol';
const footer='File Creation Time: 1228202614:01|||||||';
const alpha=[a,'AAA|A & A Common Stock|Q|N|N|100|N|N','ABC|A stock Rights|G|N|N|100|N|N','DEF|Example Fund|S|N|N|50|Y|N','TST|Discard Company|Q|Y|N|100|N|N',footer].join('\n');
const other=[b,'ABR$D|Example Preferred Series D|N|ABRpD|N|100|N|ABR-D','FINE|Trust Fund|P|FINE|Y|100|N|FINE','TXCO|Example Ordinary Shares|F|TXCO|N|100|N|TXCO',footer].join('\n');
test('both local source files independently retain real aliases, venue, origin time and coverage',()=>{
 const i=new LocalUsDirectory(),out=i.import([alpha,other]);assert.equal(out.total,6);assert.equal(out.files[0].excludedTest,1);assert.equal(out.files[0].created,'2026-12-28 14:01');
 assert.deepEqual(i.page('XNYS:ABR-D').items.map(x=>[x.symbol,x.currency,x.type]),[['ABR$D',null,'Non-ETF issue']]);assert.equal(i.page('TXSE:TXCO').items[0].exchange,'Texas Stock Exchange');
 assert.equal(i.page('ABRpD').items[0].symbol,'ABR$D');assert.equal(i.page('XNYS:AB').total,0);assert.equal(i.page('','etfs').total,2);assert.equal(i.page('','stocks').total,2);assert.equal(i.page('common stock').total,1);
 const r=i.page('','all',50,2);assert.equal(r.page,2);assert.equal(r.items.length,2);
 const j=readInstrument({...i.page('XNYS:ABR$D').items[0],referenceName:'User-selected file',referenceDate:'Time zone unknown'});assert.equal(j.symbol,'ABR$D');assert.equal(j.provider,'reference');assert.equal(j.currency,'');assert.equal(j.referenceName,'User-selected file');assert.equal(canFrame(j,'1day'),false);assert.equal(priceable(j),false);
});
test('incomplete or repeated source snapshot leaves the prior reference index intact',()=>{
 const i=new LocalUsDirectory();i.import([alpha]);
 assert.throws(()=>i.import([other,other]),/one snapshot/);assert.equal(i.page().total,3);
 assert.throws(()=>i.import([other.replace(footer,'')]),/footer/);assert.equal(i.page().total,3);
 assert.throws(()=>i.page('','wrong'),/Invalid/);assert.throws(()=>i.page('','all',0,501),/Invalid/);
 const revised=alpha.replace('AAA|','NEW|');i.import([revised]);assert.equal(i.page('AAA').total,0);assert.equal(i.page('NEW').total,1);
});

test('ACT and CQS case distinguish two independent securities, including consecutive searches with the same case fold',()=>{
 const i=new LocalUsDirectory();i.import([alpha,[b,'QPZ|One Common Stock|N|QPZ|N|100|N|QPZ','Q$Z|Different Preferred Series Z|N|QpZ|N|100|N|Q-Z','S.ONE|Only declared form|N|S.ONE|N|100|N|S.ONE','QA.V|When issued|N|QAw|N|100|N|QA#',footer].join('\n')]);
 for (const [q,s] of [['XNYS:QPZ','QPZ'],['XNYS:QpZ','Q$Z'],['XNYS:QPZ','QPZ'],['QPZ','QPZ'],['QpZ','Q$Z'],['XNYS:Q-Z','Q$Z']]){
   const v=i.page(q);assert.deepEqual(v.items.map(x=>[x.symbol,x.currency,x.provider]),[[s,null,'reference']],q);
 }
 for(const kind of ['all','stocks','etfs']){const r=i.page('XNYS:qpz',kind);assert.equal(r.total,0);assert.match(r.warning,/exact capitalization/);}
 assert.equal(i.page('XNYS:QpZ','stocks').total,0);
 assert.equal(i.page('XNYS:S-ONE').total,0);
 assert.equal(i.page('XNYS:QA#').items[0].symbol,'QA.V');
 assert.equal(i.page('XNAS:AAA').items[0].mic,'XNGS');
 assert.equal(i.page('XNAS:QPZ').total,0);
 assert.throws(()=>i.page('XNYS:QſZ'),/EXCHANGE:TICKER/);
});

test('a selected US file keeps a literal global-looking suffix; reported conditional issues are not plain stocks',()=>{
 const i=new LocalUsDirectory();i.import([[b,'QA.V|One Company Common Stock When-Issued|N|QAw|N|100|N|QA#','DP|Other Company American Depository Shares|N|DP|N|100|N|DP',footer].join('\n')]);
 assert.deepEqual(i.page('QA.V').items.map(o=>[o.symbol,o.type]),[['QA.V','Conditional issue (security name)']]);
 assert.equal(i.page('QA.V','stocks').total,0);assert.equal(i.page('XNYS:QA#','stocks').total,0);
 assert.deepEqual(i.page('','stocks').items.map(o=>o.symbol),['DP']);
});
