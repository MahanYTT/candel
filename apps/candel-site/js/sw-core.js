/* Candel - Copyright (C) 2026 MahanYTT. Public static assets only. No account, data or credential caching. */
'use strict';
const SCOPE=new URL(self.registration.scope);
const PREFIX='candel-shell:'+SCOPE.pathname+':';
const CACHE=PREFIX+'market-desk-20261229.2';
const ASSETS=['./','./file-worker.mjs','../js/local-worker-entry.mjs','../favicon.svg','../market.css','../js/market.mjs','../js/decimal.mjs','../js/desk.mjs','../js/catalog.mjs','../js/catalog-worker.mjs','../js/chart.mjs','../js/import.mjs','../js/price-file-worker.mjs','../js/node-source.mjs','../js/node-reference.mjs','../js/studies.mjs','../js/quote.mjs','../js/open-observations.mjs','../js/us-file-client.mjs','../js/us-file-worker.mjs','../js/us-file-index.mjs','../js/us-reference.mjs','../js/twse-file-controls.mjs','../js/twse-file-worker.mjs','../js/twse-issuer-file.mjs','../js/account.mjs','../js/account-pins.mjs','../js/offline.mjs'];
const permitted=new Set(ASSETS.map(p=>new URL(p,SCOPE).href));
self.addEventListener('install',event=>event.waitUntil((async()=>{
 const cache=await caches.open(CACHE);
 try{for(const url of permitted){
   const req=new Request(url,{credentials:'omit',cache:'reload',redirect:'error',mode:'same-origin'}),res=await fetch(req);
   if(!res.ok||res.redirected)throw Error('Missing shell asset');
   const ct=(res.headers.get('content-type')||'').toLowerCase();if(url.endsWith('.mjs')&&!/javascript|ecmascript/.test(ct))throw Error('Invalid module type');
   await cache.put(req,res);
 }await self.skipWaiting();}catch(e){await caches.delete(CACHE);throw e;}
})()));
self.addEventListener('activate',event=>event.waitUntil((async()=>{for(const k of await caches.keys())if(k.startsWith(PREFIX)&&k!==CACHE)await caches.delete(k);await self.clients.claim();})()));
self.addEventListener('fetch',event=>{const req=event.request,u=new URL(req.url);
 if(req.method!=='GET'||u.origin!==SCOPE.origin||u.search||req.headers.has('authorization')||!permitted.has(u.href))return;
 event.respondWith((async()=>{const c=await caches.open(CACHE),saved=await c.match(u.href);return saved||fetch(req);})());
});
