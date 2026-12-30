/* Candel. AGPL-3.0-or-later. Offline acceptance: local public-provider metadata in
 * the native cache format plus reference_oracle.py's independently parsed TSV. No
 * default user profile, account, quotes, external requests or vendor redistribution. */
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {join} from 'node:path';import {createHash} from 'node:crypto';
import {prepareDirectory,unpackDirectory,searchDirectory,visitRows} from '../apps/candel-site/js/catalog.mjs';
const [root]=process.argv.slice(2);if(!root)throw Error('Usage: node scripts/qa-qualified-corpus.mjs PATH_TO_FRESH_CENSUS_DIR');
const routes=new Map(readFileSync(new URL('../crates/candel-feed/tests/fixtures/qualified-exchange-notation.tsv',import.meta.url),'utf8').trim().split(/\r?\n/).filter(l=>!l.startsWith('#')).map(l=>l.split('\t').reverse()));
const meta=[],groups=[];
for(const [kind,file] of [['stocks','stocks-v1.cache'],['etf','etfs-v1.cache']]){
 const bytes=readFileSync(join(root,file));assert.equal(bytes.subarray(0,8).toString('ascii'),'CNDRIDX1');
 const time=Number(bytes.readBigUInt64LE(8))*1000;assert.ok(time<=Date.now()&&Date.now()-time<7200000,'expected a genuine recent retrieval');
 const wire=bytes.subarray(16);meta.push({kind,retrieved:new Date(time).toISOString(),sha256:createHash('sha256').update(wire).digest('hex')});groups.push(unpackDirectory(new TextDecoder('utf-8',{fatal:true}).decode(wire),kind,time));
}
const v=prepareDirectory(groups);const t=performance.now();let header=true,count=0,all=0,outerNameWhitespace=0;const venues={},example={};
visitRows(readFileSync(join(root,'identity-oracle.tsv'),'utf8'),'\t',650001,row=>{
 if(header){assert.deepEqual(row,['symbol','mic','exchange','currency','kind','name']);header=false;return;}
 const [ticker,mic,exchange,currency,type,name]=row;all++;const suffix=routes.get(mic);if(!suffix)return;
 const q=ticker+'.'+suffix;const r=searchDirectory(v,q);assert.equal(r.total,1,q);
 const o=r.items[0];if(name!==name.trim())outerNameWhitespace++;assert.deepEqual([o.symbol,o.mic,o.exchange,o.currency,o.type,o.name],[ticker,mic,exchange,currency,type,name.trim()],q);
 count++;venues[mic]=(venues[mic]??0)+1;
 if(['AIR.NZ','BBCA.JK','PTT.BK','MTN.JO','WALMEX.MX'].includes(q))example[q]=[o.mic,o.symbol,o.currency];
});
assert.equal(all,v.all.length);assert.equal(Object.keys(venues).length,routes.size);
console.log(JSON.stringify({scope:'Input-notation lookups of actual vendor metadata. Not price entitlement or expanded listed coverage.',metadata:meta,listings_in_source_scope:all,additional_exact_lookups:count,outer_name_whitespace:outerNameWhitespace,per_venue:venues,examples:example,elapsed_ms:Math.round(performance.now()-t)},null,2));
