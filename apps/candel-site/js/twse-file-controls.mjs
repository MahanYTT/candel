/* Candel. AGPL-3.0-or-later. Explicitly selected local issuer files only. */
import {LocalDirectoryClient} from './us-file-client.mjs';
import {TWSE_ISSUER_LINKS} from './twse-issuer-file.mjs';
import {readInstrument} from './market.mjs';

const scope='Taiwan listed issuers (local file)';
const summaryText=s=>{
  const range=s.reportDate||s.reportRange.join(' to ');
  return s.total.toLocaleString()+' uniquely identified issuers. File report date: '+range+
    '. Download date and file authenticity are unknown.'+
    (s.historical?' Historical records, not current listing status.':s.stale?' The file report is more than seven days old.':'')+
    (s.conflicts||s.skipped?' Withheld: '+s.conflicts+' conflicting company code(s), '+s.skipped+' unusable row(s).':'');
};

/** DOM owner: this component only mounts and updates its issuer-file controls.
 * The desk owns result/pager/chart rendering and calling disable() on a source
 * switch. Switching away during import may retain the valid new local index
 * but cannot silently reclaim the user's selected source. */
export function mountTwseFileControls({document:doc=globalThis.document,client=new LocalDirectoryClient('twse'),onStart=()=>{},onActivate=()=>{},onForget=()=>{},onIdle=()=>{}}={}){
  const anchor=doc.getElementById('us-files')?.closest('details');
  if(!anchor)throw Error('Missing local directory controls.');
  const make=(tag,text,id='')=>{
    const e=doc.createElement(tag);if(text)e.textContent=text;if(id)e.id=id;return e;
  };
  const link=(text,url)=>{const a=make('a',text);a.href=url;a.rel='noopener noreferrer';a.target='_blank';return a;};
  const section=make('details','','twse-file-controls');section.className='section-min';
  const heading=make('summary','Open a Taiwan issuer directory file');
  const help=make('p');help.className='micro';help.append(
    'Choose a saved copy of the Taiwan Stock Exchange listed-company file. Search issuer codes and official Chinese or English names; this file does not include prices. ',
    link('Official CSV',TWSE_ISSUER_LINKS.csv),' · ',link('Dataset 18419',TWSE_ISSUER_LINKS.dataset),' · ',link('Open data license',TWSE_ISSUER_LINKS.license));
  const label=make('label','Select Taiwan issuer CSV or JSON');label.htmlFor='twse-issuer-file';
  const input=make('input','','twse-issuer-file');input.type='file';input.accept='.csv,.json,text/csv,application/json';input.setAttribute('aria-describedby','twse-file-state');
  const use=make('button','Browse imported Taiwan issuers','use-twse-file'),forget=make('button','Forget Taiwan file','forget-twse-file');
  use.type=forget.type='button';use.hidden=forget.hidden=true;use.setAttribute('aria-pressed','false');
  const state=make('p','No Taiwan issuer file loaded. Selected files stay in this tab.','twse-file-state');state.className='micro';state.setAttribute('role','status');
  section.append(heading,help,label,input,use,' ',forget,state);anchor.after(section);

  let version=0,navigation=0,active=false,busy=false,busyFor=-1,summary=null;
  function setActive(value){active=value;use.setAttribute('aria-pressed',String(value));}
  function activate(){
    if(!summary)return;
    ++navigation;setActive(true);onActivate(summaryText(summary));
  }
  input.addEventListener('change',async()=>{
    const files=[...(input.files??[])];input.value='';if(!files.length)return;
    const job=++version,at=navigation;busy=true;busyFor=at;
    // Keep an old known-good worker/index on all invalid replacements.
    state.textContent='Reading the selected issuer file on this device.';forget.hidden=false;onStart();
    try{
      const data=await client.call('import',{files});
      if(job!==version)return;
      summary=data.summary;busy=false;use.hidden=forget.hidden=false;
      state.textContent=summaryText(summary)+' Nothing was uploaded.';
      if(at===navigation)activate();
    }catch(error){
      if(job!==version)return;
      busy=false;use.hidden=forget.hidden=!summary;
      state.textContent=(error?.message||'Cannot open the selected issuer file.')+(summary?' The previous directory is still available.':' No directory was loaded.');
      if(at===navigation){if(active&&summary)onActivate(summaryText(summary));else onIdle();}
    }
  });
  use.addEventListener('click',activate);
  forget.addEventListener('click',()=>{
    const selected=active,interrupted=busy&&busyFor===navigation;
    ++version;++navigation;busy=false;summary=null;setActive(false);client.forget();
    use.hidden=forget.hidden=true;state.textContent='Taiwan issuer file removed from this tab. Separately saved pins are unchanged.';input.focus();
    if(selected)onForget();else if(interrupted)onIdle();
  });
  return Object.freeze({
    using:()=>active, loading:()=>busy&&busyFor===navigation,
    disable:()=>{++navigation;setActive(false);},
    async search({query='',filter='all',page=0,signal}={}){
      if(!active||!summary)throw Error('Choose or activate a Taiwan issuer file first.');
      const at=navigation;
      const r=await client.call(query?'query':'page',{query,filter,page,pageSize:30},signal);
      if(!active||at!==navigation||signal?.aborted)throw Object.assign(Error('Search cancelled.'),{code:'cancelled'});
      const items=r.items.map(row=>{
        // An unauthenticated file, even one that looks official, cannot enable
        // paid history, market quotes or the independently verified node flow.
        if(row.provider!=='reference'||row.sourceVerified!==false||row.referenceProvider!=='user_file'||
          row.currency||row.mic!=='XTAI'||row.exchange!=='TWSE'||row.type!=='Listed issuer')throw Error('Invalid local issuer identity.');
        const item=readInstrument({...row,referenceOrigin:null,classification:null});
        if(!item||item.symbol!==row.symbol||item.name!==row.name)throw Error('A local issuer could not be represented without changing its identity.');
        return item;
      });
      return {items,total:r.total,page:r.page,scope,qualifier:r.warning+(r.reportDate?' File report: '+r.reportDate+'.':'')};
    }
  });
}
