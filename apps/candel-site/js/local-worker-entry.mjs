/* Candel. A local file never leaves its dedicated worker + first-party desk. */
const kinds=['price','us','twse'];
export function createLocalWorker(kind){
  if(!kinds.includes(kind))throw Error('Unknown local file reader.');
  // A worker URL under /js/ is outside /app/ and /mobile/'s opted-in service worker
  // scopes. Its entry MUST be under the current desk for imports to work fully offline.
  const path=globalThis.location?.pathname||'',scoped=/(?:^|\/)(?:app|mobile)\/(?:index\.html)?$/.test(path);
  const url=scoped?new URL('./file-worker.mjs',location.href):kind==='price'?new URL('./price-file-worker.mjs',import.meta.url):
    kind==='us'?new URL('./us-file-worker.mjs',import.meta.url):new URL('./twse-file-worker.mjs',import.meta.url);
  return new Worker(url,{type:'module',name:'candel-local-'+kind});
}
export async function bootLocalWorker(){
  const failures=e=>self.postMessage({id:e?.data?.id,type:'error',message:'The offline file reader is unavailable. Reinstall the interface or use the native app.'});
  const queue=[];const wait=e=>queue.push(e);
  self.onmessage=wait;
  try{
    if(self.name==='candel-local-price')await import('./price-file-worker.mjs');
    else if(self.name==='candel-local-us')await import('./us-file-worker.mjs');
    else if(self.name==='candel-local-twse')await import('./twse-file-worker.mjs');
    else throw Error();
    const receive=self.onmessage;if(typeof receive!=='function'||receive===wait)throw Error();
    // A File may already be waiting during asynchronous module loading. Never drop it.
    for(const e of queue)receive.call(self,e);
  }catch{self.onmessage=failures;for(const e of queue)failures(e);}
}
