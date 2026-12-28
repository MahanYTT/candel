/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
import {TD,fetchSource} from './market.mjs';
import {unpackDirectory,searchDirectory} from './catalog.mjs';
const store=new Map(), failures=new Map();let loading;
const describe=()=>({loaded:[...store].map(([kind,g])=>({kind,rows:g.rows.length,asOf:g.asOf,skipped:g.skipped})),failed:[...failures].map(([kind,message])=>({kind,message}))});
async function load(force=false){
  if(loading)return loading;
  loading=(async()=>{for(const kind of ['stocks','etf']){
    const prior=store.get(kind);if(prior&&!force&&Date.now()-prior.asOf<86400000)continue;
    try{const csv=await fetchSource(new URL(kind+'?format=CSV',TD),{kind:'text',maxBytes:48_000_000,timeout:45000});store.set(kind,unpackDirectory(csv,kind));failures.delete(kind);}
    catch(e){failures.set(kind,e.message);}
    self.postMessage({type:'state',...describe()});
  }})();try{await loading;}finally{loading=null;}
}
self.onmessage=async({data})=>{
  const id=data?.id;
  try{
    if(data?.type==='load'){await load(data.force===true);self.postMessage({id,type:'ready',...describe()});}
    if(data?.type==='query'){const results=searchDirectory(store.values(),data.query,data.page);self.postMessage({id,type:'result',...results,...describe()});}
  }catch(e){self.postMessage({id,type:'error',message:e.message||'Directory unavailable.'});}
};
