/* Candel - Copyright (C) 2026 MahanYTT. Offline shell only; market responses, accounts and keys are never cached. */
function connectReportLink(){
  const link=document.getElementById('twse-board-link');if(!link)return;
  const href=link.getAttribute('href'),label=link.textContent;if(!href)return;
  // A local file/chart lives only in this tab. The uncached exchange report must never
  // replace it, even when the OS reports online but the report's host cannot be reached.
  link.target='_blank';link.rel='noopener noreferrer';
  const refresh=()=>{
    if(navigator.onLine===false){
      link.removeAttribute('href');link.setAttribute('role','link');link.setAttribute('aria-disabled','true');link.tabIndex=0;
      link.textContent='TWSE report unavailable offline. Reconnect to browse.';
      link.removeAttribute('aria-label');link.title='The report is not stored in the offline interface.';
    }else{
      link.href=href;link.removeAttribute('role');link.removeAttribute('aria-disabled');link.removeAttribute('tabindex');
      link.textContent=label;link.setAttribute('aria-label',label+' (opens in a new tab)');link.title='Opens in a new tab, leaving your chart here.';
    }
  };
  const stay=e=>{if(navigator.onLine===false){e.preventDefault();refresh();}};
  link.addEventListener('click',stay);link.addEventListener('auxclick',stay);
  link.addEventListener('mousedown',e=>{if(e.button===1)stay(e);});
  window.addEventListener('online',refresh);window.addEventListener('offline',refresh);refresh();
}
export function attachOffline(){
  connectReportLink();
  const save=document.getElementById('offline-save'),remove=document.getElementById('offline-remove'),status=document.getElementById('offline-state');
  if(!save)return;const tell=s=>{status.textContent=s;};
  if(!isSecureContext||!('serviceWorker' in navigator)||!('caches' in globalThis)){save.disabled=remove.disabled=true;tell('This browser does not support a secure offline copy.');return;}
  const scopeUrl=new URL('./',location.href);const prefix='candel-shell:'+scopeUrl.pathname+':';
  const registration=async()=>{const r=await navigator.serviceWorker.getRegistration(scopeUrl.href);return r?.scope===scopeUrl.href&&r.active?.scriptURL===new URL('sw.js',scopeUrl).href?r:null;};
  async function paint(){try{const r=await registration();save.disabled=false;remove.disabled=!r;tell(r?'A local interface copy is installed. Prices and account responses are not saved.':'No offline copy installed.');}catch{tell('Offline storage is not available in this browser.');}}
  save.addEventListener('click',async()=>{save.disabled=remove.disabled=true;tell('Saving local interface files…');try{
    const reg=await navigator.serviceWorker.register('./sw.js',{scope:'./',updateViaCache:'none'});await reg.update();
    if(!reg.active){await new Promise((resolve,reject)=>{let tick;const deadline=setTimeout(()=>{clearInterval(tick);reject(Error());},25000);
      tick=setInterval(()=>{if(reg.active){clearInterval(tick);clearTimeout(deadline);resolve();}else if(!reg.installing&&!reg.waiting){clearInterval(tick);clearTimeout(deadline);reject(Error());}},100);});}
    await paint();
  }catch{save.disabled=false;tell('The interface copy could not be saved. Stay online and retry.');}});
  remove.addEventListener('click',async()=>{save.disabled=remove.disabled=true;try{const r=await registration();if(r)await r.unregister();for(const key of await caches.keys())if(key.startsWith(prefix))await caches.delete(key);await paint();tell('Offline interface removed. Your watchlist was not changed.');}
    catch{await paint();tell('Could not confirm removal of the local copy.');}});
  paint();
}
