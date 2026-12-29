/* Candel. A dedicated, one-file worker. Reads only the user's File object, never the network or storage. */
import {parseLocal} from './import.mjs';
let rows=null,cursor=0,opened=false;
self.onmessage=async({data})=>{
  try{
    if(data?.type==='read'&&!opened){
      opened=true;const file=data.file;
      if(!(file instanceof Blob)||typeof file.name!=='string'||file.size<=0||file.size>5*1024*1024)throw Error('Choose a nonempty CSV no larger than 5 MiB.');
      // Validate the entire source before committing anything to the desk, even for an invalid last row.
      const {bars,...meta}=parseLocal(await file.text(),file.name);rows=bars;
      self.postMessage({type:'meta',total:bars.length,meta});return;
    }
    if(data?.type==='next'&&rows){
      if(cursor===rows.length){rows=null;self.postMessage({type:'done'});self.close();return;}
      // Backpressure: one flat batch in flight instead of cloning 50,000 nested financial records at once.
      // Source numeric spellings remain strings; no BigInt/Number round trip can alter the CSV.
      const end=Math.min(cursor+1024,rows.length),batch=[];
      for(;cursor<end;cursor++){
        const b=rows[cursor],r=b.raw;batch.push([b.t,b.timestampNs??null,r.o,r.h,r.l,r.c,r.v]);
        rows[cursor]=null;
      }
      self.postMessage({type:'rows',rows:batch});return;
    }
    throw Error('The local CSV reader could not finish.');
  }catch(e){rows=null;self.postMessage({type:'error',message:e.message||'Cannot read this local price file.'});self.close();}
};
