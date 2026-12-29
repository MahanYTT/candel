/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
/* Candel | AGPL-3.0-or-later. No embedding a provider credential, connected brokerage or sample prices. */
import {defaultCrypto,MarketError,readInstrument,instrument,history,TF,canFrame,stamp,atPrice,priceable,directoryCooldowns,mergeDirectoryCooldowns,onDirectoryCooldownChange,needsTaiwanVenue,loadTaiwanVenueEvidence,checkTaiwanVenue,knownTaiwanVenueConflict} from './market.mjs';
import {suggestions,getPairs,filterPairs,reportedVenue} from './catalog.mjs';
import {CandleChart} from './chart.mjs';
import {changeLabel,ObservedStudies,Replay} from './studies.mjs';
import {observed} from './decimal.mjs';
import {nodeDirectory,nodeOfficialClose,twseEligible,canVerifyTwse} from './node-reference.mjs';
import {fetchOpenReport,chartFromOpen} from './open-observations.mjs';
import {mountTwseFileControls} from './twse-file-controls.mjs';
import {LocalDirectoryClient} from './us-file-client.mjs';
import {nodeQuote,vendorQuote,visibleMarketState} from './quote.mjs';
import {nodeHistory} from './node-source.mjs';
const hostedOnNode=document.documentElement.dataset.candelTarget==='node';
import {readLocalFile,saveCsv,observationNote,saveSourceNote} from './import.mjs';
import {attachAccount} from './account.mjs';
import {attachAccountPins} from './account-pins.mjs';
import {attachOffline} from './offline.mjs';
const $=id=>document.getElementById(id);
const say=(id,s)=>{const e=$(id);if(e)e.textContent=s;};
const el=(tag,cls,txt)=>{const e=document.createElement(tag);if(cls)e.className=cls;if(txt!=null)e.textContent=txt;return e;};
const btn=(txt,fn)=>{const b=el('button',null,txt);b.type='button';b.addEventListener('click',fn);return b;};
const spotAllowed=['licensed','local'].includes(document.documentElement.dataset.candelSpot);
const openHint=instrument('open_twse','2330','','TWSE','XTAI','Taiwan','TWD','Common Stock');let openReport=null;
let selected=openHint,frame='1day',series=null,hasKey='',seriesId='',g=0,controller=null,searchId=0,searchCtrl=null,pairs=null,pairsLoading=null,qTimer=null,mode='list',page=0,resultHits=[],resultQuery='',fromDirectory=false,worker=null,dirReady=false,dirBusy=false,dirSummary=null,dirFilter='all',totalPages=0;
let nodeDir=false,referenceCursor=null,referenceKey='',closeGeneration=0,closeRequest=null,officialRead=null;
// Coordinates only public time limits with the dedicated same-tab vendor directory worker.
onDirectoryCooldownChange(gates=>worker?.postMessage({type:'cooldowns',gates}));
let importEpoch=0,activeImport=null,noteRequest=0;
let nodeReference='combined',quoteEpoch=0,quoteRequest=null,quoteExpiry=0,priorQuote=null;
let usActive=false,usLoading=false,usSummary=null,usEpoch=0;
const usClient=new LocalDirectoryClient();
const twseLocal=mountTwseFileControls({
  onStart:()=>{searchId++;searchCtrl?.abort();},
  onActivate:description=>{usActive=false;usEpoch++;usLoading=false;nodeDir=false;referenceCursor=null;referenceKey='';dirFilter='all';$('node-dir').setAttribute('aria-pressed','false');for(const b of $('dir-filter').querySelectorAll('[data-kind]'))b.setAttribute('aria-pressed',String(b.dataset.kind==='all'));setMode('list');say('dir-status',description);},
  onForget:()=>{$('query').value='';say('dir-status','The local Taiwan issuer file was removed.');runSearch();},
  onIdle:()=>{runSearch();}
});
const usingDirectory=()=>twseLocal.using()||usActive||nodeDir||dirReady;
let provenSelection=null;
const venuePending=i=>needsTaiwanVenue(i)&&provenSelection!==i;
const storageId='candel.pins.v2';let pins=[],storageOk=true;
try{const raw=localStorage.getItem(storageId);if(raw&&raw.length<=128000){const rows=JSON.parse(raw);if(Array.isArray(rows)){const seen=new Set();for(const raw of rows.slice(0,200)){const p=readInstrument(raw);if(p&&p.provider!=='csv'&&!seen.has(p.id)){pins.push(p);seen.add(p.id);}}}}}catch{storageOk=false;}
let theme='dark';try{const saved=localStorage.getItem('candel-theme');if(saved==='light'||saved==='dark')theme=saved;}catch{}
const switchTheme=()=>{document.documentElement.dataset.theme=theme;say('theme',theme==='dark'?'Light theme':'Dark theme');};
switchTheme();$('theme').addEventListener('click',()=>{theme=theme==='dark'?'light':'dark';switchTheme();try{localStorage.setItem('candel-theme',theme);}catch{}});
function writePins(){try{localStorage.setItem(storageId,JSON.stringify(pins));storageOk=true;}catch{storageOk=false;}renderPins();}
function makeResult(i){const b=el('button','listing');b.type='button';b.dataset.symbol=i.symbol;b.dataset.venue=i.mic||i.exchange;b.append(el('strong',null,i.symbol),el('span','market',reportedVenue(i)),el('span','name',i.name||'Name not supplied'),el('small',null,[i.exchange,i.country,i.currency,i.provider==='twelve'&&i.mic==='XNZE'?'Provider label: '+i.type+' (not NZX-verified)':i.type].filter(Boolean).join(' · ')));b.addEventListener('click',()=>select(i));return b;}
function renderPins(){const box=$('pins');box.replaceChildren();if(!pins.length)box.append(el('p','micro','No pinned listings yet.'));
  for(const p of pins){const row=el('div','pin-row'),b=makeResult(p),remove=btn('×',()=>{pins=pins.filter(x=>x.id!==p.id);writePins();});remove.setAttribute('aria-label','Remove '+p.symbol+' '+p.exchange);if(knownTaiwanVenueConflict(p))b.append(el('small',null,'Exchange evidence does not establish this provider venue'));b.setAttribute('aria-label','Open '+p.name+' '+p.exchange);row.append(b,remove);box.append(row);}
  say('pins-hint',storageOk?'Saved only on this browser. Quotes are not saved.':'Browser storage is not available. Pins last only in this tab.');
  const pinned=!!selected&&pins.some(p=>p.id===selected.id);$('pin').disabled=!selected||selected.provider==='csv'||(!pinned&&venuePending(selected));$('pin').textContent=pinned?'Unpin':'Pin';$('pin').setAttribute('aria-pressed',String(pinned));
}
$('pin').addEventListener('click',()=>{if(!selected||selected.provider==='csv'||(venuePending(selected)&&!pins.some(p=>p.id===selected.id)))return;if(pins.some(p=>p.id===selected.id))pins=pins.filter(p=>p.id!==selected.id);else if(pins.length>=200){say('pins-hint','Watchlist holds up to 200 pins. Remove one before adding another.');return;}else pins.push(selected);writePins();});
function frames(){const box=$('frames');box.replaceChildren();if(!selected||selected.provider==='csv'){box.textContent='File interval';return;}if(selected.provider==='open_twse'){box.textContent='Published daily sessions';return;}if(selected.provider==='reference'||selected.provider==='twse'){box.textContent='No chart interval';return;}
  for(const [k,v] of Object.entries(TF)){if(!canFrame(selected,k))continue;const b=btn(v.label,()=>{if(frame!==k){frame=k;frames();load(false);}});b.dataset.interval=k;b.setAttribute('aria-pressed',String(frame===k));box.append(b);}
}
function ohlc(b){return b&&series?[stamp(series,b),'O '+observed(b,'o'),'H '+observed(b,'h'),'L '+observed(b,'l'),'C '+observed(b,'c'),'V '+(observed(b,'v')??'Not supplied')].join('  ·  '):'';}
let chart,studies=null;
const replay=new Replay();
function report(bar,msg){say('readout',ohlc(bar||series?.bars[replay.count-1]));if(msg!=null){say('tools-message',msg);$('trend').setAttribute('aria-pressed',String(!!chart?.drawing));}}
chart=new CandleChart($('chart'),report);
const tableSize=30;let tablePage=0;
function table(reset=false){
  const node=$('bar-table'),total=series?replay.count:0,pages=Math.ceil(total/tableSize);
  tablePage=reset?0:Math.min(Math.max(0,tablePage),Math.max(0,pages-1));
  const top=total-tablePage*tableSize,first=Math.max(0,top-tableSize);
  const frag=document.createDocumentFragment();
  for(let i=top-1;i>=first;i--){
    const b=series.bars[i],row=el('tr');
    for(const v of [stamp(series,b),...['o','h','l','c','v'].map(k=>observed(b,k))])
      row.append(el('td',null,typeof v==='string'?v:atPrice(v)));
    frag.append(row);
  }
  node.replaceChildren(frag);
  $('bars-pages').hidden=pages<=1;$('bars-newer').disabled=tablePage===0;$('bars-older').disabled=tablePage+1>=pages;
  $('bars-page').max=String(Math.max(1,pages));$('bars-page').value=String(tablePage+1);
  say('bars-range',total?'Rows '+(tablePage*tableSize+1)+' to '+(tablePage*tableSize+top-first)+' of '+total+' observations, newest first.':'No observations loaded.');
}
$('bars-newer').addEventListener('click',()=>{tablePage--;table();});
$('bars-older').addEventListener('click',()=>{tablePage++;table();});
$('bars-page-form').addEventListener('submit',e=>{e.preventDefault();const p=Number($('bars-page').value);if(Number.isInteger(p)&&p>=1&&p<=Math.ceil(replay.count/tableSize)){tablePage=p-1;table();}});
const controlIds=['replay','ema','volume','trend','clear-lines','zoom-in','zoom-out','fit','export','export-note'];
function clearChart(message){
  say('export-state','');series=null;seriesId='';$('source-credit').replaceChildren();studies=null;replay.reset(0);chart.load(null);$('replay-controls').hidden=true;$('study-reading').textContent='No observations loaded.';$('replay').setAttribute('aria-pressed','false');for(const id of controlIds)$(id).disabled=true;
  say('price','Not available');say('change','');say('observation','');say('readout','');say('source-status','');say('tools-message','');$('trend').setAttribute('aria-pressed','false');
  $('chart-notice').hidden=false;say('chart-notice',message);table(true);
}
function link(label,href){const a=el('a',null,label);a.href=href;a.rel='noreferrer';return a;}
// Directory verification must not replace the only copy of a user's local chart
// or imported source files, even when the report cannot load.
function directoryVerificationLink(label,href){const a=link(label,href);a.target='_blank';a.rel='noopener noreferrer';a.setAttribute('aria-label',label+' (opens in a new tab)');return a;}
function seriesCredit(data){const box=$('source-credit');box.replaceChildren();if(data?.observationMode==='published'){
  const r=data.sourceReport;box.append(document.createTextNode(r.attribution+' '),link('Official exchange dataset',r.dataset),document.createTextNode(' · '),link('Open data license',r.license),
  document.createTextNode(' · Listing identity: '),link('OpenFIGI',r.reference),document.createTextNode(' · '),link('Identity usage',r.referenceUse),document.createTextNode(' · '),link('Issuer register',r.issuerDataset));}
  else if(selected.provider==='twelve'){box.append(document.createTextNode('Data provided by '),link('Twelve Data','https://twelvedata.com/'));}}
function pointInTime(){
  if(!series||!replay.count)return;const data=series,last=data.bars[replay.count-1],prev=data.bars[replay.count-2],s=studies.asOf(replay.count);
  const session=data.observationMode==='published'?data.sourceReport?.listings.find(x=>x.item.id===selected.id)?.sessions.find(x=>x.t===last.t):null;
  const receipt=session?' Exchange report retrieved '+new Date(session.received).toISOString():' Loaded '+new Date(data.fetchedAt).toISOString();
  say('price',observed(last,'c')+(data.currency?' '+data.currency:''));
  say('change',prev?changeLabel(observed(last,'c'),observed(prev,'c'))+' vs prior bar':'No prior bar for a comparison');
  say('observation',(replay.active?'Replay observation: ':data.dateOnly?'Last bar date: ':selected.provider==='csv'?'Last supplied timestamp: ':'Last bar begins: ')+stamp(data,last)+(data.dateOnly?(selected.provider==='csv'?' · Date as supplied':' · Session date'):''));
  say('source-status',data.source+(data.observationMode==='cache'?' · Explicit saved snapshot from '+new Date(data.savedAt).toISOString():'')+
    (replay.active?' · Historical replay, viewing '+replay.count+' of '+data.bars.length+' observations.':' · '+data.bars.length+' source bars.')+
    receipt+'. '+(data.observationMode==='published'?'Published exchange sessions. This is a dated archive, not a live quote.':'Historical bars, not a streaming quote.'+(replay.active?'':' The latest bar may be incomplete.')));
  say('study-reading','As of '+stamp(data,last)+': EMA 20: '+(s.ema20==null?'needs 20 bars':atPrice(s.ema20))+' · RSI 14: '+
    (s.rsi14==null?(replay.count<15?'needs 15 closes':'no price movement'):s.rsi14.toFixed(2))+' · ATR 14: '+(s.atr14==null?'needs 14 bars':atPrice(s.atr14))+
    ' · Reported volume: '+s.reportedVolume+'/'+s.bars+' bars. Derived from this source, not a forecast.');
  chart.volumeAvailable=s.reportedVolume>0;$('volume').disabled=!chart.volumeAvailable;$('volume').setAttribute('aria-pressed',String(chart.showVol&&chart.volumeAvailable));
  $('ema').disabled=s.ema20==null;$('ema').setAttribute('aria-pressed',String(chart.showEma&&s.ema20!=null));
  $('replay').setAttribute('aria-pressed',String(replay.active));say('replay',replay.active?'Exit replay':'Replay bars');$('replay-controls').hidden=!replay.active;
  $('replay-back').disabled=replay.count<=1;$('replay-next').disabled=replay.count>=replay.total;$('replay-go').max=String(replay.total);$('replay-go').value=String(replay.count);
  $('exchange-card').hidden=replay.active||!hostedOnNode||(!twseEligible(selected)&&!canVerifyTwse(selected));
  $('quote-card').hidden=replay.active||!priceable(selected)||venuePending(selected);say('readout',ohlc(last));$('trend').setAttribute('aria-pressed',String(chart.drawing));table(true);
}
function show(data,id){
  series=data;seriesId=id;studies=new ObservedStudies(data.bars);replay.reset(data.bars.length);chart.load(data);$('chart-notice').hidden=true;say('chart-notice','');for(const k of controlIds)$(k).disabled=false;
  $('export-note').disabled=!globalThis.crypto?.subtle;say('export-state',globalThis.crypto?.subtle?'':'Source notes need HTTPS or localhost. Numeric CSV remains available.');
  seriesCredit(data);pointInTime();
}
function replayFrame(n){if(!replay.active)return;replay.go(n);chart.clip(replay.count);pointInTime();}
function toggleReplay(){if(!series)return;if(replay.active){replay.stop();}else{if(!replay.start())return;resetOfficial();}chart.clip(replay.count);pointInTime();}
$('replay').addEventListener('click',toggleReplay);$('replay-back').addEventListener('click',()=>replayFrame(replay.count-1));$('replay-next').addEventListener('click',()=>replayFrame(replay.count+1));
$('replay-form').addEventListener('submit',e=>{e.preventDefault();const n=Number($('replay-go').value);if(Number.isInteger(n)&&n>=1&&n<=replay.total)replayFrame(n);});
chart.onReplayKey=k=>{if(!replay.active)return false;if(k==='ArrowLeft')replayFrame(replay.count-1);else if(k==='ArrowRight')replayFrame(replay.count+1);else if(k==='Home')replayFrame(1);else if(k==='End')replayFrame(replay.total);else return false;return true;};
function resetQuote(){quoteEpoch++;quoteRequest?.abort();quoteRequest=null;clearTimeout(quoteExpiry);priorQuote=null;$('quote-value').replaceChildren();$('quote-card').hidden=!priceable(selected)||venuePending(selected);$('quote-read').disabled=false;}
function renderQuote(q,failed=''){
  const box=$('quote-value'),open=visibleMarketState(q);box.replaceChildren(el('strong',null,(failed?'Prior snapshot: ':'')+q.close+' '+q.currency),
    el('p',null,'Session '+q.session+(q.previous==null?' · Previous close not supplied':' · Previous close '+q.previous+' · '+changeLabel(q.close,q.previous))),
    el('p','micro',(q.minute==null?'Last minute-bar time not supplied':'Latest provider minute bar: '+new Date(q.minute).toISOString())+'. Not a trade timestamp.'),
    el('p','micro','Received '+new Date(q.received).toISOString()+'. '+(open===null?'No current exchange-state indication.':'Provider reported '+(open?'open':'closed')+' when checked.')));
  box.append(document.createTextNode('Data provided by '),link('Twelve Data','https://twelvedata.com/'));if(failed)box.append(el('p','micro',failed));
}
$('quote-read').addEventListener('click',async()=>{if(!priceable(selected)||replay.active||venuePending(selected))return;const q=++quoteEpoch,item=selected;quoteRequest?.abort();quoteRequest=new AbortController();const button=$('quote-read');button.disabled=true;say('quote-value','Checking the exact listing and regular-session source…');
  try{const source=hostedOnNode&&!hasKey?await nodeQuote(item,location.origin,quoteRequest.signal):await vendorQuote(item,hasKey,quoteRequest.signal);
    if(q!==quoteEpoch||selected.id!==item.id||replay.active)return;priorQuote=source;renderQuote(source);clearTimeout(quoteExpiry);const wait=source.expires-Date.now();if(wait>0)quoteExpiry=setTimeout(()=>{if(q===quoteEpoch&&priorQuote===source&&!replay.active)renderQuote(source);},wait+1);
  }catch(e){if(q!==quoteEpoch||e.code==='cancelled')return;if(priorQuote)renderQuote(priorQuote,e.message);else say('quote-value',e.message||'No verified regular-session quote.');if(e.code==='key')$('connection').open=true;}
  finally{if(q===quoteEpoch)button.disabled=false;}
});
function resetOfficial(){resetQuote();closeGeneration++;closeRequest?.abort();closeRequest=null;officialRead=null;$('exchange-card').hidden=!hostedOnNode||venuePending(selected)||(!twseEligible(selected)&&!canVerifyTwse(selected));$('exchange-close').disabled=false;say('exchange-close',canVerifyTwse(selected)?'Verify listing with OpenFIGI and check close':'Check official TWSE close');say('exchange-explain',canVerifyTwse(selected)?'The official issuer list does not state currency or share class. This optional action sends the exact ticker to OpenFIGI via your node to verify a TWD common stock, then checks the exchange report.':'One published Taiwan Stock Exchange session, separate from chart history. No price key required.');$('exchange-value').replaceChildren();}
function selectedUI(){for(const b of $('open-listings').querySelectorAll('button[data-listing-id]'))b.setAttribute('aria-pressed',String(b.dataset.listingId===selected?.id));resetOfficial();say('reload',selected.provider==='open_twse'?'Reopen published snapshot':'Refresh history');say('source-name',selected.provider==='open_twse'?'Taiwan Stock Exchange / public archive':selected.provider==='csv'?'Local observations':selected.provider==='twelve'?'Twelve Data / listed instrument':selected.provider==='coinbase'?'Coinbase Exchange / spot':selected.provider==='twse'?'Taiwan Stock Exchange / reference':'Reference listing only');
  say('symbol',selected.symbol);say('identity',[selected.name,selected.exchange,selected.mic,selected.country,selected.currency,selected.type,selected.referenceName,selected.referenceDate].filter(Boolean).join(' · '));$('reload').disabled=!['twelve','coinbase','open_twse'].includes(selected.provider);$('node-cache').hidden=!hostedOnNode||selected.provider!=='twelve'||!selected.currency;frames();renderPins();}
$('exchange-close').addEventListener('click',async()=>{
  if(!hostedOnNode||replay.active||venuePending(selected)||(!twseEligible(selected)&&!canVerifyTwse(selected)))return;const item=selected,req=++closeGeneration;closeRequest?.abort();closeRequest=new AbortController();
  const box=$('exchange-value'),button=$('exchange-close');button.disabled=true;box.textContent='Checking the official exchange report…';
  try{const c=await nodeOfficialClose(item,location.origin,closeRequest.signal,undefined,{verification:canVerifyTwse(item)?'openfigi':'listed'});if(req!==closeGeneration||item.id!==selected.id)return;
    officialRead=c;box.replaceChildren(el('strong',null,c.close+' '+c.currency),el('p',null,'Official close for '+c.session+' ('+c.timezone+'). Not an intraday quote.'),
      el('small',null,'Snapshot retrieved '+new Date(c.received).toISOString()+'. Listing checked '+new Date(c.checked).toISOString()+'. '),
      el('p','micro',c.attribution));
    if(c.sessionData){const v=c.sessionData,field=(label,value)=>label+': '+(value===null?'not reported':value);box.append(el('p',null,[field('Open',v.open),field('High',v.high),field('Low',v.low)].join(' · ')),el('p',null,[field(v.unit==='shares'?'Shares':'Fund units',v.volume),field('Transactions',v.transactions)].join(' · ')));}
    if(c.publication)box.append(link('Exact exchange publication',c.publication),document.createTextNode(' · '));
    if(c.proof)box.append(el('p','micro',c.proof.issuer+' · Venue FIGI '+c.proof.id+' · '+c.proof.attribution),link('OpenFIGI identifier source',c.proof.url),document.createTextNode(' · '),link('Identifier usage',c.proof.terms),document.createTextNode(' · '));
    const a=el('a',null,'Taiwan exchange dataset'),b=el('a',null,'Open data license');a.href=c.dataset;b.href=c.license;box.append(a,document.createTextNode(' · '),b);
  }catch(e){if(req!==closeGeneration||e.code==='cancelled')return;box.textContent=(officialRead?'Refresh failed. Prior official close: '+officialRead.close+' '+officialRead.currency+' for '+officialRead.session+'. ':'')+(e.message||'No verified exchange close.');}
  finally{if(req===closeGeneration)button.disabled=false;}
});
async function select(item){provenSelection=null;selected=item;frame=item.provider==='open_twse'?'1day':item.provider==='twelve'&&!canFrame(item,frame)?'1day':item.provider==='coinbase'&&!canFrame(item,frame)?'1h':frame;selectedUI();await load(false);}
async function load(refresh,source='provider'){
  if(selected.provider==='csv')return;
  if(activeImport){importEpoch++;activeImport.abort();activeImport=null;say('csv-state','Another chart was selected before the import completed.');}
  if(selected.provider==='coinbase'&&!spotAllowed){++g;controller?.abort();clearChart('This deployment has not enabled public Coinbase market data. Open a local CSV or select the public exchange archive.');return;}
  if(selected.provider==='open_twse'){
    const n=++g,i=selected;controller?.abort();controller=new AbortController();clearChart('Opening the attributed exchange archive…');$('reload').disabled=true;
    try{const source=openReport&&!refresh?openReport:await fetchOpenReport(location.origin,controller.signal);if(n!==g)return;openReport=source;
      const shelf=$('open-listings');shelf.replaceChildren();for(const x of source.listings){const b=btn(x.item.symbol+' · '+x.item.name,()=>select(x.item));b.dataset.listingId=x.item.id;b.setAttribute('aria-pressed',String(x.item.id===i.id));shelf.append(b);}
      const o=chartFromOpen(source,i.symbol);selected=o.item;selectedUI();
      if(o.series)show(o.series,selected.id+'|published');
      else{clearChart('This published observation has a close but not a full OHLC bar. No missing prices were filled.');say('price',o.last.close+' '+selected.currency);say('observation','Published session '+o.last.date+' (Asia/Taipei)');say('source-status','Taiwan Stock Exchange, published dated report.');seriesCredit({observationMode:'published',sourceReport:source});}
    }catch(e){if(n!==g||e.code==='cancelled')return;clearChart(e.message||'The public exchange file is unavailable. Open your own local file or choose another source.');}
    finally{if(n===g)$('reload').disabled=false;}return;
  }
  if(['twse','reference'].includes(selected.provider)){g++;controller?.abort();clearChart(selected.provider==='twse'?'This source supplies an official session close, not chart history.':'This directory identifies the listing but does not establish a chart price source or its units.');return;}
  const id=selected.id+'|'+frame,n=++g;controller?.abort();controller=new AbortController();
  const prior=refresh&&series&&seriesId===id;const i=selected,f=frame;
  if(!prior)clearChart('Loading source…');else say('source-status','Checking for an updated series…');
  $('reload').disabled=true;
  try{
    if(needsTaiwanVenue(i)){
      const evidence=await loadTaiwanVenueEvidence(location.origin);
      if(n!==g||selected!==i)return;
      checkTaiwanVenue(i,evidence);if(provenSelection!==i){provenSelection=i;selectedUI();}
    }
    const nodeWanted=hostedOnNode&&i.provider==='twelve'&&(source==='cache'||!hasKey);const data=nodeWanted?await nodeHistory(i,f,location.origin,controller.signal,undefined,{source}):await history(i,f,hasKey,controller.signal);if(n!==g)return;show(data,id);}
  catch(e){if(n!==g||e.code==='cancelled')return;const msg=e.message||'The source did not return this series.';
    if(e.code==='venue_conflict'||e.code==='venue_ambiguous'||e.code==='venue_unavailable'){
      provenSelection=null;selectedUI();clearChart(msg);
      say('source-name','Provider venue not confirmed');say('identity',i.symbol+' / Vendor-reported '+i.mic+' / Not verified for prices');
      const published=e.code==='venue_conflict'||e.code==='venue_ambiguous'||(e.code==='venue_unavailable'&&/^[1-9]\d{3}$/.test(i.symbol));
      const name=published?'Read '+i.symbol+' in the separate dated Taipei Exchange report':'Look up '+i.symbol+' in the full official Taipei Exchange dataset';
      const a=link(name,published?'/reports/tpex/?q='+encodeURIComponent(i.symbol):'https://data.gov.tw/en/datasets/11370');
      a.target='_blank';a.rel='noopener noreferrer';$('source-credit').append(a);
      say('source-status','No venue, currency, instrument class, or price was substituted. The separate TPEx report is not an XTAI chart.');return;
    }
    if(!prior){clearChart(msg);say('source-status',i.provider==='twelve'?'No substitute instrument or derivative is used.':'No other venue or currency was substituted.');}else{say('source-status','Refresh failed. Showing the prior snapshot loaded '+new Date(series.fetchedAt).toISOString()+'. '+msg);}
    if(e.code==='key'){$('connection').open=true;}if(e.retryAt)say('tools-message','Earliest retry: '+new Date(e.retryAt).toISOString()+'.');
  }finally{if(n===g)$('reload').disabled=false;}
}
$('reload').addEventListener('click',()=>load(true));$('node-cache').addEventListener('click',()=>load(false,'cache'));$('zoom-in').addEventListener('click',()=>chart.zoom(.8));$('zoom-out').addEventListener('click',()=>chart.zoom(1.25));$('fit').addEventListener('click',()=>chart.reset());$('trend').addEventListener('click',e=>{chart.drawMode(!chart.drawing);$('trend').setAttribute('aria-pressed',String(chart.drawing));if(chart.drawing&&e.detail===0)$('chart').focus();});$('clear-lines').addEventListener('click',()=>chart.clearLines());
for(const [id,prop] of [['ema','showEma'],['volume','showVol']]){$(id).addEventListener('click',()=>{chart[prop]=!chart[prop];$(id).setAttribute('aria-pressed',String(chart[prop]));chart.paint();});}
function exportView(){
  if(!series)return null;
  const replaying=replay.active;
  return {data:replaying?{...series,bars:series.bars.slice(0,replay.count)}:series,item:selected,interval:frame,replaying,
    filename:(selected.provider==='csv'?'local-observations':selected.symbol+'_'+(selected.provider==='open_twse'?'published-sessions':frame))+(replaying?'_replay':'')};
}
$('export').addEventListener('click',()=>{const v=exportView();if(v)saveCsv(v.data,v.filename);});
$('export-note').addEventListener('click',async()=>{
  const v=exportView();if(!v)return;const src=series,pos=replay.count,requested=++noteRequest,b=$('export-note');
  b.disabled=true;say('export-state','Preparing the note for this exact CSV.');
  try{
    const note=await observationNote(v.data,v.item,v.interval,{replay:v.replaying});
    if(requested!==noteRequest||series!==src||selected!==v.item||replay.active!==v.replaying||replay.count!==pos){
      if(requested===noteRequest)say('export-state','Chart changed. No source note was downloaded.');return;
    }
    saveSourceNote(note,v.filename);say('export-state','Source note prepared for '+note.observations+' observations. Match its SHA-256 to the CSV.');
  }catch(e){if(requested===noteRequest)say('export-state',e.message||'The source note could not be prepared.');}
  finally{if(requested===noteRequest)b.disabled=!series||!globalThis.crypto?.subtle;}
});
$('key-form').addEventListener('submit',e=>{e.preventDefault();const input=$('key'),k=input.value.trim();input.value='';if(!window.isSecureContext){say('key-state','Use an HTTPS page or localhost before connecting a key.');return;}
  if(!k||k.length>256||/\s|[\x00-\x1f\x7f]/.test(k)){say('key-state','Enter a nonempty key without spaces.');return;}
  resetQuote();hasKey=k;say('key-state','Key in memory for this tab. The provider verifies it on a price request.');if(selected.provider==='twelve')load(false);
});
$('forget').addEventListener('click',()=>{resetQuote();hasKey='';$('key').value='';say('key-state','Key removed from this tab.');if(selected.provider==='twelve')load(false);});
$('csv-file').addEventListener('change',async e=>{
  const file=e.target.files?.[0];e.target.value='';if(!file)return;
  // A later file choice wins even if a slower read for the first choice finishes earlier.
  // Keep the last good chart visible unless this exact selection parses completely.
  const ticket=++importEpoch,previous=g;activeImport?.abort();activeImport=null;
  if(file.size>5*1024*1024){say('csv-state','File exceeds 5 MiB. No chart was changed.');return;}
  const job=new AbortController();activeImport=job;say('csv-state','Opening '+file.name+' locally.');
  try{
    const s=await readLocalFile(file,job.signal);
    if(ticket!==importEpoch)return;
    if(previous!==g){say('csv-state','Another chart was selected before the import completed.');return;}
    const kind=s.bars.some(b=>b.v!==null)?'Local OHLC with reported volume':'Local OHLC (no volume supplied)';
    controller?.abort();g++;selected=instrument('csv','Local CSV',file.name,'File','','','',kind)||instrument('csv','Local CSV','Imported data','File','','','',kind);
    selectedUI();clearChart('Loading local file.');show(s,selected.id);say('csv-state','Opened '+s.bars.length+' rows from '+file.name+'. Nothing was uploaded.');
  }catch(err){
    if(ticket!==importEpoch)return;
    say('csv-state',previous!==g?'Another chart was selected before the import completed.':(err.message||'Cannot read this file.')+' No chart was changed.');
  }finally{if(activeImport===job)activeImport=null;}
});
// Compare only the visible raw XTAI claims against Candel's two same-date
// licensed files. No provider lookup, pricing, or mutation of the original item.
function qualifyDirectoryTaiwan(mounted){
  const wanted=mounted.filter(([i])=>i.mic==='XTAI'&&(i.provider==='twelve'||i.referenceOrigin==='twelve')&&/^[A-Z0-9]{1,24}$/i.test(i.symbol));
  if(!wanted.length)return;
  void loadTaiwanVenueEvidence(location.origin).then(index=>{
    for(const [i,b] of wanted){if(!b.isConnected)continue;const code=i.symbol.toUpperCase();
      if(index.tpex.has(code)){const why=index.twse.has(code)?'ambiguous on both dated exchange reports':'conflicts with dated Taipei Exchange (ROCO) report';b.querySelector('.market').textContent='Provider venue: XTAI · '+why+'; reference only';}
    }
  }).catch(()=>{for(const [,b] of wanted)if(b.isConnected)b.querySelector('.market').textContent='Provider venue: XTAI · venue evidence unavailable; reference only';});
}
function resultView(items,total,pageNo,source,hasMore=false,alreadyPaged=false,notes=''){
  const credit=$('directory-credit');credit.replaceChildren();if(source.includes('Twelve Data')||source.includes('reference directory')||source.includes('Stock and ETF'))credit.append(document.createTextNode('Commercial-provider metadata: '),link('Twelve Data','https://twelvedata.com/'));if(notes.includes('https://www.nzx.com/markets/NZSX'))credit.append(document.createTextNode(' Verify the code: '),directoryVerificationLink('NZX Main Board','https://www.nzx.com/markets/NZSX'),document.createTextNode(' / '),directoryVerificationLink('NZX Debt Market','https://www.nzx.com/markets/NZDX'));if(notes.includes('https://data.gov.tw/en/datasets/11370')){const q=$('query').value.trim(),code=(/^(?:ROCO|TPEX|XTAI|TWSE):([A-Z0-9]{1,24})$/i.exec(q)?.[1]||/^([A-Z0-9]{1,24})(?:\.(?:TWO|TW)|@(?:ROCO|TPEX|XTAI|TWSE))$/i.exec(q)?.[1]||'').toUpperCase();credit.append(document.createTextNode(' Verify venue: '),directoryVerificationLink(code?'Taipei Exchange report: '+code:'Taipei Exchange report','/reports/tpex/'+(code?(/^[1-9]\d{3}$/.test(code)?'?q=':'?scope=all&q=')+code:'')),document.createTextNode(' / '),directoryVerificationLink('Official TPEx dataset','https://data.gov.tw/en/datasets/11370'));}const box=$('results');box.replaceChildren();const size=30,visible=alreadyPaged?items:items.slice(pageNo*size,(pageNo+1)*size);
  const mounted=visible.map(i=>[i,makeResult(i)]);for(const [,b] of mounted)box.append(b);qualifyDirectoryTaiwan(mounted);if(!visible.length)box.append(el('p','micro','No matches in this source.'));
  totalPages=Math.max(1,Math.ceil(total/size));$('pager').hidden=!(total>size);$('jump').hidden=totalPages<=5;$('goto-page').max=String(totalPages);$('prev-page').disabled=pageNo<=0;$('next-page').disabled=(pageNo+1)*size>=total;
  say('page-count','Page '+(pageNo+1)+' of '+Math.max(1,Math.ceil(total/size)));say('search-status',source+' · '+total+' match'+(total===1?'':'es')+(hasMore?' in the provider’s capped suggestions. Use the full directory for broader results.':'.')+(notes?' '+notes:''));
}
async function runSearch(p=0){
  // The chosen file/source/page already searches the current input. A pending typed search
  // must not jump the newly selected directory back to page one half a second later.
  clearTimeout(qTimer);qTimer=null;
  const query=$('query').value.trim(),n=++searchId;searchCtrl?.abort();searchCtrl=new AbortController();page=p;resultQuery=query;resultHits=[];$('pager').hidden=true;$('jump').hidden=true;$('results').replaceChildren();
  $('dir-filter').hidden=mode!=='list'||!usingDirectory();
  if(mode==='list'&&(usLoading||twseLocal.loading())){say('search-status','Reading the selected files locally.');return;}
  if(!query&&mode==='list'&&!usingDirectory()){say('search-status','Enter a symbol or company name. Use symbol@MIC to select an exchange.');return;}
  say('search-status','Searching…');
  try{
    if(mode==='list'&&twseLocal.using()){
      fromDirectory=true;const x=await twseLocal.search({query,filter:dirFilter,page:p,signal:searchCtrl.signal});
      if(n!==searchId||!twseLocal.using())return;page=x.page;resultView(x.items,x.total,x.page,x.scope,false,true,x.qualifier);return;
    }
    if(mode==='list'&&usActive){
      fromDirectory=true;const x=await usClient.call('query',{query,filter:dirFilter,page:p,pageSize:30},searchCtrl.signal);
      if(n!==searchId||!usActive)return;
      const proven=x.items.map(r=>readInstrument({...r,country:'',referenceName:r.source,referenceDate:'File creation '+r.fileCreated+' (timezone not supplied)'}));
      if(proven.some(i=>!i))throw Error('An imported listing could not be represented without changing its identity.');
      page=x.page;resultView(proven,x.total,x.page,'Imported US directory',false,true,['Reference only. File authenticity, quote currency and price access are not verified.',x.warning].filter(Boolean).join(' '));return;
    }
    if(mode==='list'&&nodeDir){
      fromDirectory=true;const key=JSON.stringify([nodeReference,dirFilter,query]);if(p===0||referenceKey!==key){referenceCursor=null;referenceKey=key;}
      const response=await nodeDirectory({kind:dirFilter,query,page:p,pageSize:30,snapshot:referenceCursor,reference:nodeReference},location.origin,searchCtrl.signal);
      if(n!==searchId||!nodeDir)return;page=response.page;referenceCursor=response.snapshot;
      const provenance=response.sources.map(s=>s.label+': '+s.state+(s.identified!=null?' ('+s.identified.toLocaleString()+' identifiable)':'')+(s.asOf?' · report '+s.asOf:'')+(s.received?' · retrieved '+new Date(s.received).toISOString().slice(0,16)+' UTC':'')+(s.warning?' · '+s.warning:'')).join('; ');
      say('dir-status',provenance);const notes=[response.scope,response.warning,response.stale?'Some metadata is stale.':'',response.partial?'Some sources are unavailable.':''].filter(Boolean).join(' ');
      resultView(response.items,response.total,response.page,nodeReference==='twse'?'Node TWSE issuer registry':'Node reference directory',false,true,notes);return;
    }
    if(mode==='list'&&dirReady&&worker){fromDirectory=true;worker.postMessage({id:n,type:query?'query':'browse',query,page:p,pageSize:30,filter:dirFilter});return;}
    fromDirectory=false;
    if(mode==='pairs'){if(!pairs){if(!pairsLoading)pairsLoading=getPairs().then(x=>pairs=x).finally(()=>{pairsLoading=null;});await pairsLoading;}if(n!==searchId)return;resultHits=filterPairs(pairs,query);resultView(resultHits,resultHits.length,page,'Coinbase products');}
    else {const x=await suggestions(query,{signal:searchCtrl.signal});if(n!==searchId)return;resultHits=x.items;resultView(resultHits,resultHits.length,page,'Twelve Data suggestions',x.capped,false,[x.warning,x.unresolved?x.unresolved+' incomplete or ambiguous result(s) withheld.':''].filter(Boolean).join(' '));}
  }catch(e){if(n!==searchId||e.code==='cancelled')return;$('results').replaceChildren();if(nodeDir&&e.code==='snapshot'){referenceCursor=null;$('results').append(btn('Reopen page one',()=>runSearch(0)));}say('search-status',e.message+' This does not mean there are no listings.');}
}
function paging(delta){const p=Math.max(0,page+delta);if(fromDirectory){runSearch(p);return;}page=p;resultView(resultHits,resultHits.length,page,mode==='pairs'?'Coinbase products':'Twelve Data suggestions');}
$('prev-page').addEventListener('click',()=>paging(-1));$('next-page').addEventListener('click',()=>paging(1));
$('jump').addEventListener('submit',e=>{e.preventDefault();const n=Number($('goto-page').value);if(Number.isInteger(n)&&n>=1&&n<=totalPages)paging(n-1-page);});
for(const b of $('dir-filter').querySelectorAll('[data-kind]'))b.addEventListener('click',()=>{dirFilter=b.dataset.kind;for(const e of $('dir-filter').querySelectorAll('[data-kind]'))e.setAttribute('aria-pressed',String(e.dataset.kind===dirFilter));runSearch();});
$('mode-pairs').hidden=!spotAllowed;$('spot-disclosure').hidden=!spotAllowed;
function setMode(m){if(m==='pairs'&&!spotAllowed)return;mode=m;page=0;$('mode-list').setAttribute('aria-pressed',String(m==='list'));$('mode-pairs').setAttribute('aria-pressed',String(m==='pairs'));runSearch();}
$('mode-list').addEventListener('click',()=>setMode('list'));$('mode-pairs').addEventListener('click',()=>setMode('pairs'));
$('search-form').addEventListener('submit',e=>{e.preventDefault();clearTimeout(qTimer);runSearch();});
let composing=false;$('query').addEventListener('compositionstart',()=>{composing=true;clearTimeout(qTimer);});$('query').addEventListener('compositionend',()=>{composing=false;queueSearch();});
function queueSearch(){clearTimeout(qTimer);if(composing)return;searchId++;searchCtrl?.abort();$('results').replaceChildren();$('pager').hidden=true;$('jump').hidden=true;say('search-status','Waiting for your query…');qTimer=setTimeout(()=>runSearch(),550);}
$('query').addEventListener('input',queueSearch);
function dirInfo(d){const loaded=d.loaded||[],errors=d.failed||[];dirReady=loaded.length>0;dirSummary=d;$('dir-filter').hidden=mode!=='list'||!usingDirectory();
  const s=loaded.map(x=>x.kind+': '+x.rows.toLocaleString()+' usable records, fetched '+new Date(x.asOf).toISOString().slice(0,10)+(x.stale?' (stale)':'')+(x.skipped?' ('+x.skipped+' unusable records skipped)':''));
  for(const e of errors)s.push(e.kind+' unavailable: '+e.message);say('dir-status',s.join(' · ')||'Downloading public reference metadata…');}
function useImported(){if(!usSummary)return;twseLocal.disable();usActive=true;nodeDir=false;referenceCursor=null;$('node-dir').setAttribute('aria-pressed','false');setMode('list');say('dir-status',usSummary.files.map(f=>f.scope+': '+f.rows.toLocaleString()+' identifiable, creation '+f.created+' (timezone not supplied); '+f.excludedTest+' tests, '+f.unmapped+' unmapped and '+f.conflicts+' conflicts excluded').join(' · '));}
$('us-files').addEventListener('change',async e=>{const files=Array.from(e.target.files||[]);e.target.value='';if(!files.length)return;
  twseLocal.disable();const stamp=++usEpoch;usLoading=true;searchId++;searchCtrl?.abort();try{const result=await usClient.call('import',{files});if(stamp!==usEpoch)return;usLoading=false;usSummary=result.summary;$('use-us').hidden=false;$('forget-us').hidden=false;
    say('us-state',usSummary.total.toLocaleString()+' source-identified listings in memory. No file was uploaded.');useImported();}
  catch(err){if(stamp===usEpoch){usLoading=false;say('us-state',(err.message||'Cannot open the file.')+' No replacement was installed.');}}});
$('use-us').addEventListener('click',useImported);$('forget-us').addEventListener('click',()=>{usEpoch++;usActive=false;usLoading=false;usSummary=null;usClient.forget();$('use-us').hidden=true;$('forget-us').hidden=true;
  say('us-state','The imported directory was removed from this tab. Existing pins remain separate.');if(!nodeDir&&!dirReady)say('dir-status','No active full directory.');$('query').value='';runSearch();});
$('node-dir').hidden=!hostedOnNode;$('node-dir-description').hidden=!hostedOnNode;
$('node-twse').hidden=!hostedOnNode;
function browseNode(reference){if(!hostedOnNode)return;twseLocal.disable();usEpoch++;usLoading=false;nodeReference=reference;usActive=false;nodeDir=true;referenceCursor=null;referenceKey='';$('node-dir').setAttribute('aria-pressed','true');setMode('list');say('dir-status','Reading source-reported listings on your node. An uncached first request can take up to a minute.');}
$('node-dir').addEventListener('click',()=>browseNode('combined'));$('node-twse').addEventListener('click',()=>browseNode('twse'));
$('load-dir').addEventListener('click',()=>{if(dirBusy)return;twseLocal.disable();usEpoch++;usLoading=false;usActive=false;nodeDir=false;referenceCursor=null;$('node-dir').setAttribute('aria-pressed','false');try{
  if(!worker){worker=new Worker(new URL('./catalog-worker.mjs',import.meta.url),{type:'module'});worker.onmessage=({data:d})=>{
    if(d.type==='cooldowns'){mergeDirectoryCooldowns(d.gates);return;}
    if(d.type==='state'||d.type==='ready'){if(!nodeDir&&!usActive&&!twseLocal.using())dirInfo(d);if(d.type==='ready'){dirBusy=false;$('load-dir').disabled=false;say('load-dir','Refresh reference lists');if(mode==='list')runSearch();}return;}
    if(d.id!==searchId||!fromDirectory||nodeDir||usActive||twseLocal.using())return;if(d.type==='error'){say('search-status',d.message);return;}
    if(d.type==='result'){page=d.page;dirInfo(d);const qualifier=d.partial?'Partial ':d.stale?'Stale ':'';const notes=[d.warning,d.stale?'Older reference data, not an up-to-date listing guarantee.':'',d.refreshFailed?'Latest refresh failed.':'',d.unresolved?d.unresolved+' ambiguous or incomplete records withheld.':''].filter(Boolean).join(' ');resultView(d.items,d.total,d.page,qualifier+(dirFilter==='etfs'?'ETF':dirFilter==='stocks'?'Stock':'Stock and ETF')+' reference directory',false,true,notes);}
  };worker.onerror=()=>{dirBusy=false;dirReady=false;worker?.terminate();worker=null;$('load-dir').disabled=false;say('dir-status','Directory worker unavailable. Quick search is still available.');if(mode==='list')runSearch();};}
  dirBusy=true;$('load-dir').disabled=true;say('dir-status','Downloading public reference metadata on this device…');worker.postMessage({type:'load',id:0,force:!!dirSummary,gates:directoryCooldowns()});
}catch{dirBusy=false;$('load-dir').disabled=false;say('dir-status','This browser cannot run the full-directory worker. Quick search is still available.');}});
const node=$('check-node');
if(node)node.addEventListener('click',async()=>{node.disabled=true;const c=new AbortController(),timer=setTimeout(()=>c.abort(),5000);try{
 const res=await fetch(new URL('/api/v1/mobile/status',location.origin),{credentials:'omit',cache:'no-store',redirect:'error',signal:c.signal,headers:{Accept:'application/json'}});
 if(!res.ok||!(res.headers.get('content-type')||'').includes('application/json'))throw Error();
 const data=await res.json();if(data.service!=='candel-daemon'||data.broker_controls_available!==false||data.account_connected!==false)throw Error();
 say('node-state','Candel daemon '+(typeof data.version==='string'?data.version:'')+' responded. No broker account connected. No account balances or positions are available.');
 }catch{say('node-state','No compatible Candel daemon at this origin. Open the companion on your own node to check its status.');}finally{clearTimeout(timer);node.disabled=false;}});
document.addEventListener('visibilitychange',()=>{if(document.hidden)clearTimeout(qTimer);});selectedUI();load(false);

const pinOwner=attachAccountPins({getLocal:()=>pins.slice(),mergeLocal:items=>{const seen=new Set(pins.map(i=>i.id)),newItems=items.filter(i=>!seen.has(i.id)&&seen.add(i.id));if(newItems.length+pins.length>200)throw Error('This browser permits 200 pins. No change was made.');pins.push(...newItems);writePins();if(!storageOk)throw Error('Browser storage is unavailable. The selected pins are temporary in this tab, not saved on disk.');return newItems.length;}});
attachAccount({onSession:pinOwner});attachOffline();
