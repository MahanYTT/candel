/* Candel. Derived analysis of observed bars only. No indicators fetch a price or predict a return. */
import {decimal,observed} from './decimal.mjs';

export function changeLabel(cur,prev) {
  const x=decimal(cur),y=decimal(prev);
  if(!x||!y||y.units<=0n)return 'Prior price unavailable';
  const scale=Math.max(x.scale,y.scale),a=x.units*10n**BigInt(scale-x.scale),b=y.units*10n**BigInt(scale-y.scale);
  const delta=a-b;if(!delta)return '0.00%';
  const abs=delta<0n?-delta:delta;
  if(abs*10000n<b)return delta>0n?'Up less than 0.01%':'Down less than 0.01%';
  const hundredths=(abs*10000n+b/2n)/b;
  return (delta>0n?'+':'−')+(hundredths/100n).toString()+'.'+(hundredths%100n).toString().padStart(2,'0')+'%';
}

// One bounded O(n) pass. Every value at index i depends only on bars [0,i].
// ATR14 uses the first 14 available true ranges; RSI14 uses 14 close-to-close changes.
export class ObservedStudies {
  constructor(bars) {
    this.length=bars.length;this.atr=new Float64Array(bars.length).fill(NaN);
    this.rsi=new Float64Array(bars.length).fill(NaN);this.ema=new Float64Array(bars.length).fill(NaN);
    this.volumeCount=new Uint32Array(bars.length+1);
    let sumTr=0,gain=0,loss=0,sum=0;
    for(let i=0;i<bars.length;i++){
      const b=bars[i],prev=bars[i-1]?.c,tr=prev==null?b.h-b.l:Math.max(b.h-b.l,Math.abs(b.h-prev),Math.abs(b.l-prev));
      if(i<14){sumTr+=tr;if(i===13)this.atr[i]=sumTr/14;}
      else this.atr[i]=this.atr[i-1]+(tr-this.atr[i-1])/14;
      if(i>0){const d=b.c-prev,g=Math.max(0,d),l=Math.max(0,-d);
        if(i<=14){gain+=g/14;loss+=l/14;}else{gain+=(g-gain)/14;loss+=(l-loss)/14;}
        if(i>=14&&(gain!==0||loss!==0))this.rsi[i]=loss===0?100:gain===0?0:100-100/(1+gain/loss);
      }
      if(i<20){sum+=b.c;if(i===19)this.ema[i]=sum/20;}
      else this.ema[i]=this.ema[i-1]+2/21*(b.c-this.ema[i-1]);
      this.volumeCount[i+1]=this.volumeCount[i]+(observed(b,'v')==null?0:1);
    }
  }
  asOf(count) {
    if(!Number.isInteger(count)||count<=0||count>this.length)return null;
    const i=count-1,num=v=>Number.isFinite(v)?v:null;
    return {atr14:num(this.atr[i]),rsi14:num(this.rsi[i]),ema20:num(this.ema[i]),reportedVolume:this.volumeCount[count],bars:count};
  }
}
export class Replay {
  constructor(){this.reset(0);}
  reset(count){this.total=Number.isSafeInteger(count)&&count>=0?count:0;this.count=this.total;this.active=false;}
  start(){if(!this.total)return false;this.active=true;this.count=1;return true;}
  stop(){this.active=false;this.count=this.total;}
  go(count){if(!this.active||!Number.isSafeInteger(count))return this.count;return this.count=Math.max(1,Math.min(this.total,count));}
  step(by){return this.go(this.count+by);}
}
