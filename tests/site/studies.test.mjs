import test from 'node:test';
import assert from 'node:assert/strict';
import {changeLabel,ObservedStudies,Replay} from '../../apps/candel-site/js/studies.mjs';
test('exact displayed changes keep their direction above binary-float resolution',()=>{
 for(const [a,b,v] of [['9007199254740993','9007199254740992','Up less than 0.01%'],['1.00000000','1.00000001','Down less than 0.01%'],['100.00','1e2','0.00%'],['3','2','+50.00%'],['3','4','−25.00%'],['0.99995','1','Down less than 0.01%'],['1','0','Prior price unavailable']])assert.equal(changeLabel(a,b),v);
});
const bars=Array.from({length:42},(_,i)=>({o:100+i,h:101+i,l:99+i,c:100+i,v:i%5===0?null:i}));
test('indicators are causal, ambiguous flat RSI and insufficient windows are not numbers',()=>{
 const full=new ObservedStudies(bars);assert.equal(full.asOf(1).rsi14,null);assert.equal(full.asOf(14).atr14,2);assert.equal(full.asOf(14).rsi14,null);assert.equal(full.asOf(15).rsi14,100);assert.ok(Math.abs(full.asOf(20).ema20-109.5)<1e-10);
 for(let n=1;n<=bars.length;n++){const own=new ObservedStudies(bars.slice(0,n)).asOf(n);assert.deepEqual(own,full.asOf(n));}
 const flat=new ObservedStudies(bars.map(x=>({...x,c:100,v:0})));assert.equal(flat.asOf(42).rsi14,null);assert.equal(flat.asOf(42).reportedVolume,42);assert.equal(full.asOf(1).reportedVolume,0);
});
test('replay starts and steps at precisely one source observation, even on a short file',()=>{
 for(const n of [1,2,6,300,50000]){
  const r=new Replay();assert.equal(r.start(),false);r.reset(n);assert.equal(r.active,false);assert.equal(r.start(),true);assert.equal(r.count,1);assert.equal(r.step(-500),1);
  assert.equal(r.step(1),Math.min(2,n));assert.equal(r.go(Infinity),r.count);assert.equal(r.go(n+1),n);r.stop();assert.equal(r.count,n);assert.equal(r.active,false);
 }
});
