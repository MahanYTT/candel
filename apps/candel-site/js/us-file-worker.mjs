/* Candel. AGPL-3.0-or-later. This worker reads selected File objects only; it performs no network or disk writes. */
import {LocalUsDirectory} from './us-file-index.mjs';
const library=new LocalUsDirectory();
self.onmessage=async({data})=>{
  try{
    if(data.type==='import'){
      const fs=data.files;
      if(!Array.isArray(fs)||!fs.length||fs.length>2||fs.some(f=>!f||typeof f.text!=='function'||!Number.isSafeInteger(f.size)||f.size<=0||f.size>8*1024*1024))throw Error('Choose up to two directory files, up to 8 MiB each.');
      self.postMessage({id:data.id,type:'ready',summary:library.import(await Promise.all(fs.map(f=>f.text())))});
    }else if(data.type==='query'){
      self.postMessage({id:data.id,type:'result',...library.page(data.query,data.filter,data.page,data.pageSize)});
    }
  }catch(e){self.postMessage({type:'error',id:data.id,message:e.message||'The imported directory could not be read.'});}
};
