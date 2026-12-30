/* Candel. Explicit, revision-checked transfers of public listing identifiers on a local node.
 * No contact details, filenames, quotes, private notes, price keys or account tokens are copied. */
import {instrument, readInstrument, readBoundedText, knownTaiwanVenueConflict} from './market.mjs';

const providers = new Set(['twelve', 'twse', 'coinbase', 'binance', 'reference']);
const references = new Set(['twelve', 'twse', 'coinbase', 'binance', 'sec', 'nasdaq_trader']);
const keys = ['market_provider','reference_provider','symbol','exchange','mic_code','currency','instrument_type','classification'];
const text = (value, limit) => typeof value === 'string' && value.length > 0 && value.length <= limit && value.trim() === value && !/[\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]/.test(value);
const optional = (value, limit) => value === null || text(value, limit);
const ownerId = value => typeof value === 'string' && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(value);
const keyOf = row => JSON.stringify([row.market_provider,row.symbol,row.exchange,row.mic_code,row.currency,row.instrument_type,row.market_provider === 'reference' ? row.reference_provider : null]);
const explain = row => [row.symbol, row.mic_code || row.exchange, row.currency || 'unit not supplied', row.instrument_type || 'type not supplied', row.reference_provider || row.market_provider].join(' · ');
function valid(row) {
  return row && typeof row === 'object' && !Array.isArray(row) && Object.keys(row).length === keys.length && keys.every(k => Object.hasOwn(row,k))
    && providers.has(row.market_provider) && (row.reference_provider === null || references.has(row.reference_provider))
    && text(row.symbol,64) && text(row.exchange,96) && (row.mic_code === null || /^[A-Z0-9]{4}$/.test(row.mic_code))
    && optional(row.currency,16) && optional(row.instrument_type,96)
    && (row.classification === null || (row.classification === 'listed_issuer' && row.reference_provider === 'twse'));
}
export function asAccountPin(item) {
  if(!item || !providers.has(item.provider) || knownTaiwanVenueConflict(item)) return null;
  const row = {market_provider:item.provider, reference_provider:item.provider === 'reference' ? item.referenceOrigin ?? null : item.provider,
    symbol:item.symbol, exchange:item.exchange, mic_code:item.mic || null, currency:item.currency || null,
    instrument_type:['Listed issuer','Type not supplied'].includes(item.type) ? null : item.type || null,
    classification:item.classification ?? null};
  return valid(row) ? row : null;
}
export function fromAccountPin(row) {
  if(!valid(row) || row.market_provider === 'binance') return null;
  const type=row.instrument_type || (row.classification === 'listed_issuer' ? 'Listed issuer' : 'Type not supplied');
  const i=instrument(row.market_provider,row.symbol,row.market_provider==='coinbase'?row.symbol:'',row.exchange,row.mic_code||'','',row.currency||'',type);
  if(!i) return null;
  return readInstrument({...i,referenceOrigin:row.reference_provider,classification:row.classification});
}
export function parsePinSnapshot(raw, owner, now=Date.now()) {
  if(!ownerId(owner) || !raw || raw.schema_version !== 1 || raw.owner_id !== owner || !Number.isSafeInteger(raw.revision) || raw.revision < 0 ||
    typeof raw.exists !== 'boolean' || (raw.exists ? !(raw.revision>0 && Number.isSafeInteger(raw.updated_at_ms) && raw.updated_at_ms>0 && raw.updated_at_ms<=now+300000) : raw.revision!==0 || raw.updated_at_ms!==null) ||
    !Array.isArray(raw.pins) || raw.pins.length>200 || (!raw.exists && raw.pins.length) || raw.pins.some(p=>!valid(p)) ||
    new Set(raw.pins.map(keyOf)).size!==raw.pins.length) throw Error('The node did not confirm a valid pin list for the current account.');
  return raw;
}
export async function accountPinRequest(owner, change=null, fetcher=globalThis.fetch, signal) {
  if(!ownerId(owner)) throw Error('Verify your account session first.');
  if(change && (!['merge','remove'].includes(change.mode) || !Number.isSafeInteger(change.expected_revision) || change.expected_revision<0 || !Array.isArray(change.pins) || !change.pins.length || change.pins.length>200 || !change.pins.every(valid))) throw Error('Select valid listing identifiers first.');
  if(signal?.aborted) throw Error('Cancelled.');
  const ctrl=new AbortController(),abort=()=>ctrl.abort(),timer=setTimeout(abort,10000);
  signal?.addEventListener('abort',abort,{once:true});
  try {
    const headers={Accept:'application/json','X-Candel-Session':'cookie'};
    if(change)headers['Content-Type']='application/json';
    const body=change?JSON.stringify({owner_id:owner,expected_revision:change.expected_revision,mode:change.mode,pins:change.pins.map(p=>Object.fromEntries(keys.map(k=>[k,p[k]])))}):undefined;
    const res=await fetcher('/api/v1/account/pins',{method:change?'PUT':'GET',headers,body,credentials:'same-origin',mode:'same-origin',referrerPolicy:'same-origin',redirect:'error',cache:'no-store',signal:ctrl.signal});
    if(!res.ok){
      const error=Error(({401:'Your session is no longer active. Check your account again.',403:'This node did not authorize the request.',409:'The account or remote list changed. Preview the latest list before trying again.',413:'The node permits 200 pins. No change was confirmed.',422:'The node rejected one or more identifiers.',503:'Account storage is unavailable. No change was confirmed.'})[res.status]||'The node did not confirm this transfer. Preview again before retrying.');
      error.status=res.status;throw error;
    }
    if(!/^application\/json(?:\s*;|$)/i.test(res.headers.get('Content-Type')||''))throw Error('The node did not return a pin list.');
    return parsePinSnapshot(JSON.parse(await readBoundedText(res,128*1024)),owner);
  }finally{clearTimeout(timer);signal?.removeEventListener('abort',abort);}
}
export function attachAccountPins({getLocal,mergeLocal}) {
  const panel=document.getElementById('account-pins-panel');
  if(!panel||document.documentElement.dataset.candelTarget!=='node')return ()=>{};
  const $=id=>document.getElementById(id);
  let owner=null,snapshot=null,epoch=0,busy=false,controller=null;
  const state=$('account-pin-state'),local=$('account-pin-local'),remote=$('account-pin-remote');
  const picks=(box)=>[...box.querySelectorAll('input:checked')].map(e=>e._listing);
  function rows(container,items,label) {
    container.replaceChildren();
    for(const entry of items){
      const line=document.createElement('label'),check=document.createElement('input');check.type='checkbox';check._listing=entry;
      line.className='pin-transfer-row';line.append(check,document.createTextNode(explain(entry)));container.append(line);
    }
    if(!items.length){const p=document.createElement('p');p.className='micro';p.textContent=label;container.append(p);}
  }
  function buttons(){
    $('account-pin-preview').disabled=busy||!owner;
    $('account-pin-push').disabled=busy||!snapshot||!picks(local).length;
    $('account-pin-pull').disabled=busy||!snapshot||!picks(remote).length||picks(remote).some(x=>!fromAccountPin(x));
    $('account-pin-remove').disabled=busy||!snapshot||!picks(remote).length;
    for(const c of panel.querySelectorAll('input[type=checkbox]'))c.disabled=busy;
  }
  function draw(){
    const items=getLocal(),eligible=items.map(asAccountPin).filter(Boolean);
    rows(local,snapshot?eligible:[],snapshot?'No transferable local listing identifiers.':'Preview the account list first.');
    rows(remote,snapshot?.pins??[],snapshot?'No listing identifiers on this account.':'Not loaded.');
    $('account-pin-limit').textContent=snapshot&&eligible.length!==items.length?(items.length-eligible.length)+' device-only pin(s) cannot be transferred.':'';
    buttons();
  }
  async function run(mode){
    if(!owner||busy)return;
    const stamp=epoch,selectedOwner=owner,request=new AbortController();controller=request;busy=true;buttons();
    try{
      if(mode==='preview'){
        const fresh=await accountPinRequest(owner,null,undefined,request.signal);
        if(stamp!==epoch||owner!==selectedOwner)return;snapshot=fresh;
        state.textContent='Previewed '+snapshot.pins.length+' account pin(s), revision '+snapshot.revision+'. No pins were changed.';
      }else{
        const previous=snapshot,entries=picks(mode==='merge'?local:remote);
        if(!previous||!entries.length)throw Error('Preview and select one or more pins first.');
        if(mode==='local'){
          const fresh=await accountPinRequest(owner,null,undefined,request.signal);
          if(stamp!==epoch||owner!==selectedOwner)return;
          if(fresh.revision!==previous.revision)throw Object.assign(Error('The account list changed. Preview it again before copying.'),{status:409});
          const add=entries.map(fromAccountPin);if(add.some(x=>!x))throw Error('This desk cannot open that kind of pin. No local pins changed.');
          const n=mergeLocal(add);state.textContent='Added '+n+' pin(s) to this browser. No account data was changed.';
        }else{
          const reply=await accountPinRequest(owner,{expected_revision:previous.revision,mode,pins:entries},undefined,request.signal);
          if(stamp!==epoch||owner!==selectedOwner)return;
          snapshot=reply;state.textContent='Node confirmed revision '+reply.revision+' with '+reply.pins.length+' pin(s). No local pins were removed.';
        }
      }
    }catch(error){if(stamp!==epoch)return;snapshot=null;state.textContent=error?.message||'Transfer not confirmed. Preview the list again.';}
    finally{if(stamp===epoch){busy=false;controller=null;draw();}}
  }
  panel.addEventListener('change',buttons);
  for(const [id,mode] of [['preview','preview'],['push','merge'],['pull','local'],['remove','remove']])$('account-pin-'+id).addEventListener('click',()=>run(mode));
  panel.addEventListener('toggle',()=>{if(panel.open&&owner)draw();});
  return (next)=>{next=ownerId(next)?next:null;if(next===owner)return;epoch++;controller?.abort();owner=next;snapshot=null;busy=false;panel.hidden=!owner;state.textContent='Nothing synced. Preview is read-only.';draw();};
}
