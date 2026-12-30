/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
import {TD,fetchSource,MarketError,mergeDirectoryCooldowns,directoryCooldowns} from './market.mjs';
import {unpackDirectory,prepareDirectory,searchDirectory,browseDirectory} from './catalog.mjs';

export const FRESH_MS=3*60*60*1000,MAX_STALE_MS=24*60*60*1000;
const BACKOFF_MS=60_000;
// Explicit, anonymous source requests. Queries and pagination only use the
// worker's memory; a paused or overnight tab never upgrades stale metadata
// into a fresh listing claim without an actual refresh.
export function createDirectoryWorker({fetcher,now=Date.now,post=()=>{}}={}){
  const store=new Map(),failures=new Map(),gates=new Map();
  let active,lastGroups=[],index=null,blockedUntil=0;
  function describe(){
    const at=now(),loaded=[],failed=[],expired=[];
    for(const kind of ['stocks','etf']){
      const entry=store.get(kind),failure=failures.get(kind);
      if(entry?.expiredSummary){
        expired.push(entry.expiredSummary);
      }else if(entry){
        const age=at-entry.asOf;
        const summary={kind,rows:entry.rows.length,rawRows:entry.rawRows,skipped:entry.skipped,excluded:entry.excluded,asOf:entry.asOf,stale:age<0||age>=FRESH_MS||Boolean(failure)};
        if(age>=0&&age<=MAX_STALE_MS)loaded.push(summary);
        else {
          // A suspended mobile tab should not retain hundreds of thousands of
          // unusable rows just to explain which reference file has expired.
          expired.push(summary);store.set(kind,{asOf:entry.asOf,expiredSummary:summary});
          index=null;lastGroups=[];
        }
      }
      if(failure)failed.push({kind,...failure});
    }
    const partial=loaded.length!==2;
    return {loaded,failed,expired,partial,refreshFailed:failed.length>0,stale:loaded.some(x=>x.stale)};
  }
  function view(){
    const state=describe();
    if(!state.loaded.length)throw new MarketError('unavailable','No usable reference directory. Choose Load or Refresh; this is not a zero-listing result.');
    const groups=state.loaded.map(x=>store.get(x.kind));
    if(!index||groups.length!==lastGroups.length||groups.some((g,n)=>g!==lastGroups[n])){
      index=prepareDirectory(groups);lastGroups=groups;
    }
    return {state,index};
  }
  async function load(force=false){
    if(active)return active;
    if(blockedUntil>now())return;
    active=(async()=>{
      // Sequential downloads limit peak memory on small mobile devices. No
      // request is made just by opening the page, searching, or changing page.
      for(const kind of ['stocks','etf']){
        const at=now(),previous=store.get(kind),failure=failures.get(kind);
        if(failure&&failure.retryAt>at)continue;
        const somePaused=[...failures.values()].some(f=>f.retryAt>at);
        if((!force||somePaused)&&previous&&!previous.expiredSummary&&at>=previous.asOf&&at-previous.asOf<FRESH_MS)continue;
        try{
          const csv=await fetchSource(new URL(kind+'?format=CSV',TD),{kind:'reference',fetcher,now,gates,maxBytes:kind==='stocks'?48*1024*1024:24*1024*1024,timeout:60000});
          const record=unpackDirectory(csv,kind,now());
          store.set(kind,record);failures.delete(kind);
          // Release the old flattened index before allocating the other file.
          index=null;lastGroups=[];
        }catch(e){
          const checked=now(),providerRetryAt=Number.isSafeInteger(e.providerRetryAt)?e.providerRetryAt:null;
          const retryAt=Math.max(checked+BACKOFF_MS,Number.isFinite(e.retryAt)?e.retryAt:0);
          const safeMessage=e instanceof MarketError?e.message:'Reference directory unavailable.';
          const message=safeMessage;
          if(e.code==='limited'||e.httpStatus===503)post({type:'cooldowns',gates:directoryCooldowns(gates,checked)});
          failures.set(kind,{message,code:e.code||'unavailable',status:e.httpStatus??null,retryAt,providerRetryAt});
          // Respect provider-wide throttles for both reference endpoints.
          if(e.code==='limited'){
            blockedUntil=retryAt;
            for(const other of ['stocks','etf']){if(other!==kind&&!store.has(other)&&!failures.has(other))
              failures.set(other,{message,code:'limited',status:e.httpStatus??null,retryAt,providerRetryAt});}
            break;
          }
        }
        post({type:'state',...describe()});
      }
    })();
    try{await active;}finally{active=null;}
  }
  return async data=>{
    const id=data?.id;
    try{
      if(data?.type==='cooldowns'||data?.type==='load')mergeDirectoryCooldowns(data.gates,gates,now());
      if(data?.type==='cooldowns')return;
      if(data?.type==='load'){await load(data.force===true);post({id,type:'ready',...describe()});return;}
      if(data?.type==='query'||data?.type==='browse'){
        const {state,index}=view(),size=data.pageSize??30;
        const result=data.type==='browse'?browseDirectory(index,data.filter,data.page,size):
          searchDirectory(index,data.query,data.page,size,data.filter);
        post({id,type:'result',...result,...state});return;
      }
    }catch(e){post({id,type:'error',code:e.code||'unavailable',message:e instanceof MarketError?e.message:'Reference directory unavailable.',...describe()});}
  };
}
if(typeof self!=='undefined'&&typeof self.postMessage==='function'){
  const receive=createDirectoryWorker({post:message=>self.postMessage(message)});
  self.onmessage=({data})=>receive(data);
}
