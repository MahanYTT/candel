/* Candel – Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later. */
import {observed} from './decimal.mjs';
import {defaultCrypto,history,stamp} from './market.mjs';
let theme='dark';try{theme=localStorage.getItem('candel-theme')==='light'?'light':'dark';}catch{}document.documentElement.dataset.theme=theme;
const note=document.getElementById('sample-state'),price=document.getElementById('sample-price');
try{const s=await history(defaultCrypto,'1h'),last=s.bars.at(-1);price.textContent=observed(last,'c')+' USD';note.textContent='Last hourly candle opens '+stamp(s,last.t)+'. This is a historical bar, not a live quote.';}
catch(e){price.textContent='Price unavailable';note.textContent=e.message+' No substitute price was used.';}
