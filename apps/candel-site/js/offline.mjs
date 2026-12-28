/* Candel - Copyright (C) 2026 MahanYTT. Offline shell only; market responses, accounts and keys are never cached. */
export function attachOffline(){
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
