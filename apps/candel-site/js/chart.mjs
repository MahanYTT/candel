/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
import {atPrice,stamp} from './market.mjs';
import {observed} from './decimal.mjs';
export function ema(values,n=20){
  const out=Array(values.length).fill(null);if(values.length<n)return out;
  let m=0;for(let i=0;i<n;i++)m+=values[i]/n;out[n-1]=m;
  for(let i=n;i<values.length;i++)out[i]=m+=2/(n+1)*(values[i]-m);return out;
}
export class CandleChart{
  constructor(canvas,report){
    this.canvas=canvas;this.ctx=canvas.getContext('2d');this.report=report;this.series=null;this.count=65;this.end=0;this.hover=null;this.showEma=true;this.showVol=true;
    this.a=null;this.lines=[];this.drawing=false;this.keyboardPoint=null;this.drag=null;this.frame=0;this.geometry=null;this.media=window.matchMedia('(prefers-color-scheme: light)');
    this.resize=new ResizeObserver(()=>this.paint());this.resize.observe(canvas);this.themes=new MutationObserver(()=>this.paint());this.themes.observe(document.documentElement,{attributes:true,attributeFilter:['data-theme']});
    canvas.addEventListener('keydown',e=>{if(!this.series)return;if(this.keyboardDraw(e.key)){e.preventDefault();return;}if(this.onReplayKey?.(e.key)){e.preventDefault();return;}switch(e.key){case 'ArrowLeft':this.pan(-5);break;case 'ArrowRight':this.pan(5);break;case '+':case '=':this.zoom(.8);break;case '-':this.zoom(1.25);break;case 'Home':this.reset();break;case 'Escape':this.drawMode(false);break;default:return;}e.preventDefault();});
    canvas.addEventListener('wheel',e=>{if(!this.series || !(e.ctrlKey||e.metaKey||document.activeElement===canvas))return;e.preventDefault();this.zoom(e.deltaY>0?1.12:.9,this.pos(e).x);},{passive:false});
    canvas.addEventListener('pointerdown',e=>{if(!this.series||e.button!==0)return;const pos=this.pos(e);if(this.drawing){const a=this.anchor(pos);if(a){this.keyboardPoint=null;this.place(a);}return;}this.drag={x:pos.x,y:pos.y,end:this.end,id:e.pointerId};canvas.setPointerCapture?.(e.pointerId);});
    canvas.addEventListener('pointermove',e=>{if(!this.series)return;const p=this.pos(e),g=this.geometry;if(!g)return;
      if(this.drag && this.drag.id===e.pointerId){const dx=p.x-this.drag.x;if(Math.abs(dx)>3){this.end=this.boundEnd(this.drag.end-Math.round(dx/g.step));this.hover=null;}}
      if(!this.drag||Math.abs(p.x-this.drag.x)<=3)this.hover=this.anchor(p)?.index??null;
      this.report(this.hover==null?null:this.series.bars[this.hover]);this.paint();
    });
    const up=()=>{this.drag=null;};canvas.addEventListener('pointerup',up);canvas.addEventListener('pointercancel',up);canvas.addEventListener('lostpointercapture',up);
    canvas.addEventListener('pointerleave',()=>{if(this.drag)return;this.hover=null;this.report(null);this.paint();});
  }
  pos(e){const r=this.canvas.getBoundingClientRect();return {x:e.clientX-r.left,y:e.clientY-r.top};}
  anchor(p){const g=this.geometry;if(!g||p.x<g.left||p.x>g.right||p.y<g.top||p.y>g.bottom)return null;return {index:Math.min(g.last,Math.max(g.first,g.first+Math.floor((p.x-g.left)/g.step))),v:g.max-(p.y-g.top)*(g.max-g.min)/(g.bottom-g.top)};}
  drawMode(on){
    this.drawing=on;this.a=null;this.keyboardPoint=null;
    this.report(null,on?'Choose two points on the chart. Keyboard: Left/Right for a bar, Up for high, Down for low, O for open, C for close. Enter places a point; Escape cancels.':'');this.paint();
  }
  place(point){
    if(!this.drawing||point.index<0||point.index>=this.visibleEnd())return;
    if(this.lines.length>=64){this.drawMode(false);this.report(null,'Up to 64 trend lines can be shown at once. Clear lines to add another.');return;}
    if(!this.a){this.a=point;this.report(this.series.bars[point.index],'Choose the second point.');}
    else if(this.a.index===point.index&&this.a.v===point.v){this.report(this.series.bars[point.index],'Choose a different second point.');}
    else{
      this.lines.push({a:this.a,z:point,seen:this.visibleEnd()});this.a=null;this.drawing=false;this.keyboardPoint=null;this.hover=null;this.report(null,'Trend line added.');
    }
    this.paint();
  }
  keyboardDraw(key){
    const limit=this.visibleEnd();if(!this.drawing||!limit)return false;
    if(key==='Escape'){this.drawMode(false);this.hover=null;this.report(null,'Trend line cancelled.');return true;}
    const field=key==='ArrowUp'?'h':key==='ArrowDown'?'l':key.toLowerCase()==='o'?'o':key.toLowerCase()==='c'?'c':null;
    const allowed=['ArrowLeft','ArrowRight','Home','End','Enter',' '];if(!field&&!allowed.includes(key))return false;
    const p=this.keyboardPoint||{index:Math.min(limit-1,Math.max(0,this.end-1)),field:'c'};
    if(key==='ArrowLeft')p.index--;if(key==='ArrowRight')p.index++;if(key==='Home')p.index=0;if(key==='End')p.index=limit-1;
    p.index=Math.min(limit-1,Math.max(0,p.index));if(field)p.field=field;this.keyboardPoint=p;
    // Never reveal later bars during replay. Follow a keyboard cursor beyond the current viewport.
    if(p.index>=this.end)this.end=this.boundEnd(p.index+1);else if(p.index<this.end-this.count)this.end=this.boundEnd(p.index+this.count);
    const bar=this.series.bars[p.index],value=bar[p.field];this.hover=p.index;
    if(key==='Enter'||key===' '){this.place({index:p.index,v:value});return true;}
    this.report(bar,'Trend point: '+stamp(this.series,bar)+' · '+({o:'Open',h:'High',l:'Low',c:'Close'}[p.field])+' '+observed(bar,p.field)+'. Enter places this point.');this.paint();return true;
  }
  clearLines(){this.lines=[];this.drawMode(false);}
  load(series){this.series=series;this.limit=series?.bars.length||0;this.lines=[];this.a=null;this.drawing=false;this.keyboardPoint=null;this.ema=series?ema(series.bars.map(b=>b.c)):[];this.reset();}
  visibleEnd(){return Math.max(0,Math.min(this.limit||0,this.series?.bars?.length||0));}
  clip(count,follow=true){this.limit=Math.max(0,Math.min(Math.floor(count)||0,this.series?.bars.length||0));this.end=follow?this.visibleEnd():this.boundEnd(this.end);this.hover=null;this.a=null;this.drag=null;this.drawing=false;this.keyboardPoint=null;this.geometry=null;this.paint();}
  reset(){this.count=65;this.end=this.visibleEnd();this.hover=null;this.paint();}
  boundEnd(e){const n=this.visibleEnd();return Math.min(n,Math.max(Math.min(this.count,n),Math.round(e)));}
  pan(n){if(!this.series)return;this.end=this.boundEnd(this.end+n);this.hover=null;this.paint();}
  zoom(f,x){if(!this.series)return;const n=this.visibleEnd(),old=Math.min(this.count,n),c=Math.max(Math.min(12,n),Math.min(260,n,Math.round(old*f)));
    const g=this.geometry,frac=(x==null||!g)?1:Math.max(0,Math.min(1,(x-g.left)/(g.right-g.left)));this.count=c;this.end=this.boundEnd(this.end+(c-old)*(1-frac));this.paint();}
  paint(){if(!this.frame)this.frame=requestAnimationFrame(()=>{this.frame=0;this.render();});}
  render(){
    const can=this.canvas,g=this.ctx;if(!g)return;const W=Math.max(1,can.clientWidth),H=Math.max(1,can.clientHeight),dpr=Math.max(1,Math.min(2,window.devicePixelRatio||1));
    if(can.width!==Math.round(W*dpr)||can.height!==Math.round(H*dpr)){can.width=Math.round(W*dpr);can.height=Math.round(H*dpr);}
    g.setTransform(dpr,0,0,dpr,0,0);g.clearRect(0,0,W,H);const css=getComputedStyle(can),color=k=>css.getPropertyValue(k).trim();
    const grid=color('--line'),fg=color('--muted'),up=color('--up'),down=color('--down'),accent=color('--accent');g.font='11px ui-monospace, monospace';g.lineWidth=1;
    const series=this.series;if(!series?.bars.length){this.geometry=null;return;}
    const end=this.boundEnd(this.end),first=Math.max(0,end-this.count),last=end-1,b=series.bars.slice(first,end);if(!b.length)return;
    const left=8,right=Math.max(30,W-(W<520?62:86)),top=17,bottom=H-24-(this.showVol&&this.volumeAvailable!==false?Math.min(53,H*.17):0),step=(right-left)/b.length;
    let low=Infinity,high=-Infinity;for(let i=0;i<b.length;i++){low=Math.min(low,b[i].l);high=Math.max(high,b[i].h);const m=this.ema[first+i];if(this.showEma&&m!=null){low=Math.min(low,m);high=Math.max(high,m);}}
    const pad=Math.max((high-low)*.09,Math.abs(high)*.00001,1e-12);low-=pad;high+=pad;
    this.geometry={left,right,top,bottom,step,first,last,min:low,max:high};
    const px=i=>left+((i-first)+.5)*step,py=v=>top+(high-v)*(bottom-top)/(high-low);
    for(let i=0;i<=4;i++){const y=top+(bottom-top)*i/4;g.strokeStyle=grid;g.beginPath();g.moveTo(left,y+.5);g.lineTo(right,y+.5);g.stroke();g.fillStyle=fg;g.textAlign='left';g.fillText(atPrice(high-(high-low)*i/4),right+5,y+4,Math.max(30,W-right-6));}
    const maxVol=b.reduce((m,x)=>Math.max(m,x.v||0),0),cWidth=Math.max(1,Math.min(14,step*.68));
    for(let i=0;i<b.length;i++){const v=b[i],x=px(i+first),col=v.c>=v.o?up:down;g.strokeStyle=g.fillStyle=col;g.beginPath();g.moveTo(x,py(v.h));g.lineTo(x,py(v.l));g.stroke();g.fillRect(x-cWidth/2,Math.min(py(v.o),py(v.c)),cWidth,Math.max(1,Math.abs(py(v.o)-py(v.c))));
      if(this.showVol&&v.v!=null&&maxVol>0){const h=(H-bottom-28)*v.v/maxVol;g.globalAlpha=.38;g.fillRect(x-cWidth/2,H-22-h,cWidth,h);g.globalAlpha=1;}
    }
    if(this.showEma){g.beginPath();let started=false;for(let i=first;i<end;i++){const m=this.ema[i];if(m==null)continue;if(!started)g.moveTo(px(i),py(m));else g.lineTo(px(i),py(m));started=true;}g.strokeStyle=accent;g.lineWidth=1.5;g.stroke();g.lineWidth=1;}
    g.save();g.beginPath();g.rect(left,top,right-left,bottom-top);g.clip();g.strokeStyle=accent;for(const line of this.lines){const {a,z,seen}=line;if(seen>this.visibleEnd()||a.index>=this.visibleEnd()||z.index>=this.visibleEnd())continue;g.beginPath();g.moveTo(px(a.index),py(a.v));g.lineTo(px(z.index),py(z.v));g.stroke();}if(this.a){g.fillStyle=accent;g.beginPath();g.arc(px(this.a.index),py(this.a.v),3,0,Math.PI*2);g.fill();}const k=this.keyboardPoint;
    if(this.drawing&&k&&k.index>=first&&k.index<end){g.strokeStyle=fg;g.lineWidth=2;g.beginPath();g.arc(px(k.index),py(series.bars[k.index][k.field]),5,0,Math.PI*2);g.stroke();}g.restore();
    if(this.hover!=null&&this.hover>=first&&this.hover<end){const x=px(this.hover);g.strokeStyle=fg;g.setLineDash([3,5]);g.beginPath();g.moveTo(x,top);g.lineTo(x,H-22);g.stroke();g.setLineDash([]);}
    g.fillStyle=fg;g.textAlign='left';g.fillText(stamp(series,b[0]),left,H-5,Math.min(160,(right-left)*.49));g.textAlign='right';g.fillText(stamp(series,b.at(-1)),right,H-5,Math.min(160,(right-left)*.49));
  }
}
