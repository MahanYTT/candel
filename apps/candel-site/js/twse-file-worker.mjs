/* Candel. This worker indexes only the user's selected government-format file. */
import {LocalTwseDirectory,FILE_LIMIT} from './twse-issuer-file.mjs';
export function createTwseFileWorker(post,now=Date.now){
  const library=new LocalTwseDirectory();let generation=0;
  return async data=>{
    try{
      if(data.type==='import'){
        const ticket=++generation,files=data.files;
        if(!Array.isArray(files)||files.length!==1)throw Error('Choose one official TWSE listed-company CSV or JSON file.');
        const f=files[0];
        if(!f||typeof f.arrayBuffer!=='function'||!Number.isSafeInteger(f.size)||f.size<=0||f.size>FILE_LIMIT)throw Error('Choose one nonempty official TWSE file up to 8 MiB.');
        const bytes=new Uint8Array(await f.arrayBuffer());if(ticket!==generation)throw Error('A newer file selection replaced this import.');
        const summary=library.import(bytes,now());post({id:data.id,type:'ready',summary});
      }else if(data.type==='query'||data.type==='page'){
        post({id:data.id,type:'result',...library.page(data.query??'',data.kind??data.filter??'all',data.page??0,data.pageSize??30,now())});
      }else throw Error('Unsupported local issuer-directory action.');
    }catch(e){post({id:data.id,type:'error',message:e instanceof Error?e.message:'The imported issuer directory could not be read.'});}
  };
}
if(typeof self!=='undefined'&&typeof self.postMessage==='function'){
  const receive=createTwseFileWorker(m=>self.postMessage(m));self.onmessage=({data})=>receive(data);
}