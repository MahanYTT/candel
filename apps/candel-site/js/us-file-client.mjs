/* Candel. A local worker import is opt-in. No file name, bytes or ticker are transmitted. */
export class LocalDirectoryClient {
  #worker=null;#id=0;#pending=new Map();#type;
  constructor(type='us'){if(type!=='us'&&type!=='twse')throw Error('Unknown local reference file type.');this.#type=type;}
  async call(type,args,signal) {
    if(signal?.aborted)throw Object.assign(Error('Search cancelled.'),{code:'cancelled'});
    if(!this.#worker){
      this.#worker=new Worker(this.#type==='twse'?new URL('./twse-file-worker.mjs',import.meta.url):new URL('./us-file-worker.mjs',import.meta.url),{type:'module'});
      this.#worker.onmessage=({data})=>{const action=this.#pending.get(data.id);if(!action)return;
        if(data.type==='error')action.reject(Error(data.message));else action.resolve(data);};
      this.#worker.onerror=()=>this.forget('The local reference worker stopped. Reopen your file.');
    }
    const id=++this.#id;
    return new Promise((resolve,reject)=>{
      const clean=()=>{clearTimeout(timer);this.#pending.delete(id);signal?.removeEventListener('abort',cancel);};
      const cancel=()=>{clean();reject(Object.assign(Error('Search cancelled.'),{code:'cancelled'}));};
      const timer=setTimeout(()=>{clean();reject(Error('The local reference worker did not answer in time.'));},20000);
      this.#pending.set(id,{resolve:x=>{clean();resolve(x);},reject:x=>{clean();reject(x);}});
      signal?.addEventListener('abort',cancel,{once:true});
      try{this.#worker.postMessage({id,type,...args});}catch(e){this.#pending.get(id)?.reject(e);}
    });
  }
  forget(msg='Imported files removed from this tab.') {
    this.#worker?.terminate();this.#worker=null;
    for(const action of [...this.#pending.values()])action.reject(Error(msg));
  }
}
