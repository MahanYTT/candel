/* Candel. A local, dated exchange publication, not a quote source, account or order interface. */
const FIELDS = ['code','name','open','high','low','close','shares','transactions'];
const editions=Object.freeze({
  twse:{dataset:'https://data.gov.tw/en/datasets/11549',resource:'https://www.twse.com.tw/exchangeReport/STOCK_DAY_ALL?response=open_data',file:'twse-daily-report.json'},
  tpex:{dataset:'https://data.gov.tw/en/datasets/11370',resource:'https://www.tpex.org.tw/web/stock/aftertrading/DAILY_CLOSE_quotes/stk_quote_result.php?l=zh-tw&o=data',file:'tpex-venue-evidence.json'}
});
const LICENSE = 'https://data.gov.tw/en/license';
const LIMIT = 4_000_000;
const PAGE = 30;
const plain = (value, limit) => typeof value === 'string' && value.length > 0 && value.length <= limit &&
  value === value.trim() && !/[\p{Cc}\p{Cf}]/u.test(value);
const requireThat = (ok, reason) => {if (!ok) throw Error(reason);};
const dayOf = value => {
  if(typeof value !== 'string' || !/^\d{4}-\d\d-\d\d$/.test(value))return null;
  const ms=Date.parse(value+'T00:00:00Z');
  return Number.isFinite(ms) && new Date(ms).toISOString().slice(0,10) === value ? ms : null;
};
const digits = s => typeof s === 'string' && /^(?:0|[1-9]\d{0,19})$/.test(s) && BigInt(s) < (1n<<64n);
const price = s => typeof s === 'string' && /^(?:0|[1-9]\d{0,15})(?:\.\d{1,8})?$/.test(s) &&
  /[1-9]/.test(s);
const scal = s => {const [h,t='']=s.split('.');return BigInt(h)*100000000n+BigInt(t.padEnd(8,'0'));};
export function selectBoardEdition(exchange, params) {
  if(exchange!=='tpex')return {scope:'four',file:editions.twse.file};
  const query=params.get('q')||'',explicit=params.get('scope');
  const all=explicit==='all'||(explicit!=='four' && /^[a-z\d][a-z\d._-]{0,31}$/i.test(query) && !/^[1-9]\d{3}$/.test(query));
  return {scope:all?'all':'four',file:all?'tpex-all-issues.json':editions.tpex.file};
}
export function readBoard(doc, now=Date.now(), exchange='twse', scope='four') {
  const edition=editions[exchange];requireThat(edition && (exchange==='twse'||exchange==='tpex'),'Unknown edition.');
  requireThat(doc?.schema_version === 1 && doc?.dataset_url === edition.dataset && doc.resource_url === edition.resource &&
    doc.license_url === LICENSE && plain(doc.attribution,800) && /Open Government Data Licen[cs]e.{0,12}1\.0/i.test(doc.attribution) &&
    /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/.test(doc.retrieved_at) && Array.isArray(doc.fields) &&
    doc.fields.length === FIELDS.length && FIELDS.every((f,i)=>doc.fields[i]===f),'Unknown report format or missing attribution.');
  const received=Date.parse(doc.retrieved_at), date=dayOf(doc.session_date);
  requireThat(date!==null && Number.isFinite(received) && received<=now+300000 && new Date(received).toISOString().replace('.000Z','Z')===doc.retrieved_at &&
    date<=received+8*3600000 && typeof doc.source_sha256==='string' && /^[a-f0-9]{64}$/.test(doc.source_sha256) &&
    Number.isSafeInteger(doc.source_bytes) && doc.source_bytes>0 && doc.source_bytes<=LIMIT,'Unverified publication date or source fingerprint.');
  requireThat(Array.isArray(doc.rows) && doc.rows.length>0 && doc.rows.length<=20000 && doc.row_count===doc.rows.length,'Invalid published row count.');
  if(exchange==='tpex') {
    const complete=scope==='all', subset=scope==='four';
    requireThat((complete||subset) && Number.isSafeInteger(doc.source_row_count) && /^[a-f0-9]{64}$/.test(doc.twse_source_sha256) &&
      (complete ? doc.source_row_count===doc.rows.length : doc.source_row_count>=doc.rows.length && doc.rows.every(r=>Array.isArray(r)&&/^[1-9]\d{3}$/.test(r[0]))),
      'Unverified Taipei Exchange scope or comparison edition.');
  }
  const codes=new Set();let closes=0;
  for(const row of doc.rows) {
    requireThat(Array.isArray(row) && row.length===FIELDS.length && typeof row[0]==='string' && /^[a-z\d][a-z\d._-]{0,31}$/i.test(row[0]) &&
      !codes.has(row[0]) && plain(row[1],200),'Unusable or ambiguous report identity.');
    codes.add(row[0]);
    const [,,o,h,l,c,v,n]=row;
    requireThat([o,h,l,c].every(x=>x===null||price(x)) && [v,n].every(x=>x===null||digits(x)) &&
      (v===null||n===null||BigInt(n)<=BigInt(v)), 'Invalid reported prices or quantities.');
    requireThat([o,c].every(x=>x===null||((l===null||scal(l)<=scal(x))&&(h===null||scal(x)<=scal(h)))) &&
      (l===null||h===null||scal(l)<=scal(h)), 'Contradictory reported OHLC.');
    if(c!==null)closes++;
  }
  requireThat(closes===doc.reported_closes,'Reported coverage does not match the data.');
  return doc;
}

export function filteredRows(board, query='', filter='all') {
  const q=query.trim().toLocaleUpperCase('en');
  return board.rows.filter(r=>(filter==='missing'?r[5]===null:filter==='priced'?r[5]!==null:true) &&
    (!q||r[0].toLocaleUpperCase('en').includes(q)||r[1].toLocaleUpperCase('en').includes(q)));
}

async function start(){
  const $=id=>document.getElementById(id);
  const c=new AbortController(),timer=setTimeout(()=>c.abort(),10000);
  try{
    const exchange=document.documentElement.dataset.exchange || 'twse';
    if(!['twse','tpex'].includes(exchange))throw Error('Unknown exchange.');
    const params=new URL(location.href).searchParams;
    const {scope,file}=selectBoardEdition(exchange,params);
    const res=await fetch('../../open-data/'+file,{mode:'same-origin',credentials:'omit',cache:'no-cache',redirect:'error',referrerPolicy:'no-referrer',signal:c.signal});
    if(!res.ok||!/^application\/json(?:;|$)/i.test(res.headers.get('Content-Type')||''))throw Error('The saved publication is unavailable.');
    const {readBoundedText}=await import('../../js/market.mjs');
    const doc=readBoard(JSON.parse(await readBoundedText(res,LIMIT)),Date.now(),exchange,scope);
    $('edition').textContent=doc.session_date;
    $('coverage').textContent=doc.row_count.toLocaleString('en')+' published rows · '+doc.reported_closes.toLocaleString('en')+' reported closes · '+(doc.row_count-doc.reported_closes).toLocaleString('en')+' without a close.';
    if(exchange==='tpex'){
      const all=scope==='all';
      $('scope-'+scope).setAttribute('aria-current','page');
      $('coverage').textContent+=all?' Scope: the complete published edition, including funds, warrants and other issues. Not a list of common shares.':' Scope: all four-digit codes beginning 1 to 9, from '+doc.source_row_count.toLocaleString('en')+' instruments in the source file; other codes are available in the complete edition.';
    }
    $('credit').textContent=doc.attribution;
    $('retrieval').textContent='Retrieved '+doc.retrieved_at+' · Original CSV SHA-256: '+doc.source_sha256;
    let page=0, items=doc.rows;
    const rows=$('rows'),state=$('state');
    function paint(){
      const pages=Math.ceil(items.length/PAGE);page=Math.min(Math.max(0,page),Math.max(0,pages-1));
      const slice=items.slice(page*PAGE,(page+1)*PAGE),frag=document.createDocumentFragment();
      for(const row of slice){
        const tr=document.createElement('tr');
        for(let i=0;i<row.length;i++){
          const cell=document.createElement(i===0?'th':'td');if(i===0)cell.scope='row';
          cell.textContent=row[i]===null?'Not reported':row[i];if(row[i]===null)cell.className='missing';
          tr.append(cell);
        }frag.append(tr);
      }
      rows.replaceChildren(frag);
      state.textContent=items.length?('Showing '+(page*PAGE+1).toLocaleString('en')+' to '+(page*PAGE+slice.length).toLocaleString('en')+' of '+items.length.toLocaleString('en')+' matching rows.'):'No matching rows in this published edition.';
      $('page').textContent=pages?'Page '+(page+1)+' of '+pages:'No pages';
      $('prev').disabled=page===0;$('next').disabled=page+1>=pages;
      const jump=$('page-input');jump.disabled=pages<=1;jump.max=String(Math.max(1,pages));jump.value=pages?String(page+1):'';$('go').disabled=pages<=1;
    }
    function search(){items=filteredRows(doc,$('query').value,$('filter').value);page=0;paint();}
    $('query').disabled=$('filter').disabled=false;
    $('query').addEventListener('input',search);$('filter').addEventListener('change',search);
    $('prev').addEventListener('click',()=>{page--;paint();});$('next').addEventListener('click',()=>{page++;paint();});
    $('jump').addEventListener('submit',e=>{e.preventDefault();const p=$('page-input').valueAsNumber;if(Number.isSafeInteger(p)&&p>=1&&p<=Math.ceil(items.length/PAGE)){page=p-1;paint();}});
    const supplied=params.get('q');
    if(exchange==='tpex' && plain(supplied,160)){
      $('query').value=supplied;
      const exact=doc.rows.find(r=>r[0]===supplied);
      if(exact){items=[exact];page=0;paint();}else search();
    }else paint();
  }catch{ $('edition').textContent='Not available';$('state').textContent='This report could not be verified or loaded. No market values are shown.'; }
  finally{clearTimeout(timer);}
}
if(typeof document!=='undefined')void start();
