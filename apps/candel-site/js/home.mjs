/* Candel. Attributed, contemporaneously published open data only. No private third-party requests. */
import {fetchOpenReport,chartFromOpen} from './open-observations.mjs';
let theme='dark';try{theme=localStorage.getItem('candel-theme')==='light'?'light':'dark';}catch{}document.documentElement.dataset.theme=theme;
const note=document.getElementById('sample-state'),price=document.getElementById('sample-price'),title=document.getElementById('sample-title'),credits=document.getElementById('home-credit');
try{const r=await fetchOpenReport(location.origin),x=chartFromOpen(r,'2330');title.textContent=x.item.symbol+' · '+x.item.name;price.textContent=x.last.close+' '+x.item.currency;
note.textContent='Official close for '+x.last.date+' (Asia/Taipei), not a live quote. Data retrieved '+new Date(x.last.received).toISOString().slice(0,16)+' UTC.';
if(credits){credits.textContent=r.attribution+' ';for(const [text,href] of [['Dataset',r.dataset],['License',r.license],['Listing identity: OpenFIGI',r.reference]]){const a=document.createElement('a');a.textContent=text;a.href=href;a.rel='noreferrer';credits.append(a,document.createTextNode(' '));}}
}catch(e){price.textContent='Observation unavailable';note.textContent=e.message+' No substitute price was used.';}
