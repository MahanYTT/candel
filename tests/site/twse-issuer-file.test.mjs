/* Synthetic local fixtures; the public application does not import these. */
import test from 'node:test';
import assert from 'node:assert/strict';
import {LocalTwseDirectory,parseTwseIssuerFile,TWSE_ISSUER_LINKS} from '../../apps/candel-site/js/twse-issuer-file.mjs';
import {createTwseFileWorker} from '../../apps/candel-site/js/twse-file-worker.mjs';
import {LocalDirectoryClient} from '../../apps/candel-site/js/us-file-client.mjs';
const date=Date.parse('2026-12-28T20:00:00Z');
const wire=(code,name,sh,eng,report='1151227')=>({'出表日期':report,'公司代號':code,'公司名稱':name,'公司簡稱':sh,'英文簡稱':eng,'上市日期':'20100102','電子郵件信箱':'ignored-contact-marker','董事長':'ignored-officer-marker','普通股每股面額':'USD par value is not a trading currency'});
const example=[wire('1623','大東電業廠股份有限公司','大東電','TEWC'),wire('910322','測試海外發行人','測試','Receipt issuer')];
function asCSV(rows){
  const hs=Object.keys(rows[0]),esc=s=>'"'+s.replaceAll('"','""')+'"';
  return '\uFEFF'+[hs.map(esc).join(','),...rows.map(r=>hs.map(k=>esc(r[k])).join(','))].join('\r\n');
}
test('real schema, Unicode, leading zeros and original strings survive both format paths; private fields never survive',()=>{
  const withZero=[...example,wire('00043','Quoted "short", name','A','','1151227')];
  for(const raw of [JSON.stringify(withZero),asCSV(withZero),new TextEncoder().encode(asCSV(withZero))]){
    const store=new LocalTwseDirectory(),summary=store.import(raw,date);
    assert.deepEqual([summary.total,summary.reportDate,summary.verified,summary.retrievedAt],[3,'2026-12-27',false,null]);
    assert.equal(summary.importedAt,date);assert.equal(summary.stale,false);assert.equal(summary.datasetUrl,TWSE_ISSUER_LINKS.dataset);
    for(const q of ['1623.TW','TWSE:1623','XTAI:1623','TEWC','大東電業']){
      const p=store.page(q,'all',0,30,date);assert.equal(p.total,1);
      const h=p.items[0];assert.equal(h.symbol,'1623');assert.equal(h.name,'大東電業廠股份有限公司');
      assert.equal(h.currency,'');assert.equal(h.provider,'reference');assert.equal(h.sourceVerified,false);assert.equal(h.referenceProvider,'user_file');
      assert.match(h.referenceName,/not authenticated/);assert.equal(h.referenceDate,'2026-12-27');
      assert(!JSON.stringify(p).includes('ignored-'));assert(!JSON.stringify(p).includes('par value'));
    }
    assert.equal(store.page('00043.TW').items[0].name,'Quoted "short", name');assert.equal(store.page('43.TW').total,0);
    assert.equal(store.page('1623.TWO').total,0);assert.equal(store.page('XJPX:1623').total,0);
    const typed=store.page('1623','stocks');assert.equal(typed.total,0);assert.match(typed.warning,/Choose All/);
    const old=store.page('','all',0,30,date+40*86_400_000);assert.equal(old.stale,true);assert.match(old.warning,/dated/);
  }
});
test('conflicts removed, duplicated rows collapsed, failed import preserves last usable file and dates are never inferred from import',()=>{
  const lib=new LocalTwseDirectory();const badReport=wire('BAD','future','future','future','9990101'),badListing=wire('X','future listing','future','future');
  badListing.上市日期='20991201';
  const r=lib.import(JSON.stringify([...example,example[0],wire('910322','Another company','測試','Other'),badReport,badListing]),date);
  assert.deepEqual([r.total,r.conflicts,r.skipped,r.duplicates,r.rawRows],[1,1,2,1,6]);
  assert.throws(()=>lib.import('{"not":"a source"}',date));assert.equal(lib.page('TEWC').total,1);
  assert.throws(()=>lib.import(JSON.stringify([wire('a','1','1','1'),wire('a','2','2','2')]),date));
  assert.equal(lib.page('1623.TW').total,1);
  const old=wire('H','Historical issuer','H','Historical','1000101');old.上市日期='20000101';
  const archive=parseTwseIssuerFile(JSON.stringify([old]),date);assert(archive.summary.stale&&archive.summary.historical);
});
test('bounded worker reads no network, refuses invalid files, and never installs a late replacement',async()=>{
  const output=[],worker=createTwseFileWorker(m=>output.push(m),()=>date);
  await worker({type:'page',id:0});assert.equal(output.at(-1).type,'error');
  const bytes=new TextEncoder().encode(JSON.stringify(example));
  let go;const slow={size:bytes.length,arrayBuffer:()=>new Promise(r=>{go=r;})};
  const first=worker({type:'import',id:1,files:[slow]});
  await worker({type:'import',id:2,files:[new Blob([bytes])]});assert.equal(output.at(-1).summary.total,2);
  go(bytes.buffer);await first;assert.equal(output.at(-1).type,'error');assert.match(output.at(-1).message,/newer/);
  await worker({type:'query',id:3,query:'1623',filter:'all',pageSize:1e6});assert.equal(output.at(-1).items[0].provider,'reference');assert.equal(output.at(-1).pageSize,100);
  await worker({type:'import',id:4,files:[]});assert.equal(output.at(-1).type,'error');
  await worker({type:'query',id:5,query:'910322'});assert.equal(output.at(-1).total,1);
  assert.throws(()=>new LocalDirectoryClient('https://unrelated.example/bogus'));
});
