/* Candel - Copyright (C) 2026 MahanYTT. AGPL-3.0-or-later; see LICENSE and NOTICE. */
import {TD, CB, MarketError, fetchSource, providerFailure, retryAt, instrument, textField} from './market.mjs';

// Source exchange suffixes are input notation only. A matching provider row
// must still confirm the listing. Alternate HKEX numeric notation is strict,
// exchange-qualified and non-ambiguous; never rewrite a returned listing ID.
const suffixes=Object.freeze({
  AS:'XAMS',PA:'XPAR',BR:'XBRU',LS:'XLIS',L:'LSE',DE:'XETR',F:'XFRA',MI:'XMIL',
  ST:'XSTO',CO:'XCSE',HE:'XHEL',OL:'XOSL',SW:'XSWX',VI:'XWBO',TO:'XTSE',V:'XTSX',
  AX:'XASX',HK:'XHKG',T:'XJPX',TW:'XTAI',TWO:'ROCO',KS:'XKRX',KQ:'XKOS',
  BO:'XBOM',NS:'XNSE',SI:'XSES',SS:'XSHG',SZ:'XSHE',SA:'BVMF',
  BE:'XBER',DU:'XDUS',HM:'XHAM',HA:'XHAN',MU:'XMUN',SG:'XSTU',BD:'XBUD',IC:'XICE',JK:'XIDX',
  IR:'XDUB',TA:'XTAE',KW:'XKUW',RG:'XRIS',VS:'XLIT',KL:'XKLS',MX:'XMEX',NZ:'XNZE',WA:'XWAR',
  QA:'DSMD',JO:'XJSE',MC:'XMAD',BK:'XBKK',IS:'XIST',AE:'XDFM',CN:'XCNQ',SN:'XSGO'
});
export const canon=s=>String(s).normalize('NFKD').replace(/\p{M}/gu,'').toLowerCase().trim();
const nameKey=s=>/[^\x00-\x7f]/.test(s)?canon(s).replace(/[^\p{L}\p{N}]+/gu,''):s.toLowerCase().replace(/[^a-z0-9]+/g,'');
const tickerKey=s=>s.toLowerCase().replaceAll('-','.');
const validTicker=s=>typeof s==='string' && s===s.trim() && s.length>0 && s.length<=64 &&
  /[A-Za-z0-9]/.test(s) && /^[A-Za-z0-9._^ &@!+/'-]+$/.test(s) && !s.startsWith('/') && !s.endsWith('/') && !s.includes('//');
// A compact dotted identifier can be a literal share class or unsupported market
// notation. Never turn its fragments into unrelated fuzzy issuer-name matches.
export const dottedStockSpelling=s=>validTicker(s)&&!s.includes(' ')&&/^.+\.[A-Za-z]{1,8}$/.test(s);
const dottedNote='No exact source ticker matches this dotted spelling. For an unrecognized exchange suffix, use MIC:TICKER or search by company name.';
const nzxNote="NZX: the instrument type is the provider's label, not a verified equity classification. Check the original code on the NZX Main Board https://www.nzx.com/markets/NZSX and Debt Market https://www.nzx.com/markets/NZDX before treating it as a stock. No exchange membership or price access is implied.";
const tpSource='https://data.gov.tw/en/datasets/11370';
const commercialTaiwan=(i)=>i?.mic==='XTAI' && (i.provider==='twelve'||i.referenceOrigin==='twelve') && /^[A-Z0-9]{1,24}$/i.test(i.symbol);
function tpexNote(items,q) {
  const local=q&&['ROCO','TPEX','XTAI','TWSE'].includes(q.venue)&&/^[A-Z0-9]{1,24}$/i.test(q.term);
  if(local&&['ROCO','TPEX'].includes(q.venue))return 'Check ROCO:'+q.term+' in the separate dated Taipei Exchange report. A commercial-provider XTAI:'+q.term+' is not confirmation of this listing. No live price or security class is inferred. Official dataset: '+tpSource;
  if(local&&!items.length)return 'This provider did not confirm XTAI:'+q.term+'. A missing commercial record is not proof that the instrument does not exist. Check the original code against the separate dated Taipei Exchange report: '+tpSource;
  if(items.some(commercialTaiwan))return 'A provider-reported XTAI venue is not proof of a Taiwan Stock Exchange listing. Some codes trade instead on Taipei Exchange (ROCO). Check the separate dated official report before using the listing: '+tpSource;
  return '';
}
export function reportedVenue(i){return commercialTaiwan(i)?'Provider venue: XTAI (not exchange-verified)':i.mic||i.exchange;}
const noVenueNote='A provider record has this ticker but no verified venue. It cannot confirm this exchange or a price. Check a primary exchange directory separately.';
const validVenue=s=>typeof s==='string' && s===s.trim() && /^[A-Za-z0-9 ._-]{1,50}$/.test(s) && /[A-Za-z0-9]/.test(s);
const validText=(s,max=512)=>typeof s==='string' && s.length<=max && !/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/u.test(s);
const stockTypes=new Set(['Stock','Common Stock','ETF','Preferred Stock','REIT','American Depositary Receipt','Global Depositary Receipt',
  'Depositary Receipt','Closed-end Fund','Trust','Limited Partnership']);
const sameVenue=(x,m,want,suffix='')=>{
  if(!want)return true;
  if(typeof x!=='string'||typeof m!=='string')return false;
  const venue=x.toUpperCase(),mic=m.toUpperCase();
  if(suffix)return want==='LSE'?venue==='LSE'&&(mic==='XLON'||mic==='AIMX'):mic===want;
  if(want==='XNAS')return mic==='XNAS'||(venue==='NASDAQ'&&['XNGS','XNMS','XNCM'].includes(mic));
  return venue===want||mic===want;
};
const comparison=(a,b)=>a<b?-1:a>b?1:0;
const upperTicker=s=>/[a-z]/.test(s)?s.toUpperCase():s;

export function parseQuery(raw){
  const q=textField(raw,256);
  if(!q||!validText(q))throw new MarketError('query','Enter a company name, ticker or EXCHANGE:TICKER.');
  let term=q,venue='',suffix='';
  if(q.includes(':')){
    const parts=q.split(':');if(parts.length!==2)throw new MarketError('query','Use EXCHANGE:TICKER.');
    venue=parts[0].trim().toUpperCase();term=parts[1].trim();
    if(!validVenue(venue)||!validTicker(term))throw new MarketError('query','Use EXCHANGE:TICKER.');
  } else {
    // Support legacy SYMBOL@MIC without splitting literal provider tickers such
    // as 1401@F. Use EXCHANGE:TICKER for any ambiguous @ or . suffix.
    const dot=q.lastIndexOf('.'),at=q.lastIndexOf('@');
    // A real source ticker can contain @F/@S. In 1401@F.T the final .T is
    // the notation and the complete 1401@F spelling must reach the source.
    if(dot>0&&validTicker(q.slice(0,dot))&&Object.hasOwn(suffixes,q.slice(dot+1).toUpperCase())){
      suffix=q.slice(dot+1).toUpperCase();term=q.slice(0,dot);venue=suffixes[suffix];
    }else{
      if(at>=0&&(!q.slice(0,at).trim()||!q.slice(at+1).trim()))throw new MarketError('query','Use a full ticker or SYMBOL@MIC.');
      const tail=at<0?'':q.slice(at+1).trim().toUpperCase();
      if(at>=0&&tail.length>=2&&validVenue(tail)&&validTicker(q.slice(0,at).trim())){
        venue=tail;term=q.slice(0,at).trim();
      }
    }
  }
  const folded=nameKey(term);if(!folded)throw new MarketError('query','Enter a company name or ticker.');
  return {term,venue,suffix,literal:!venue&&dottedStockSpelling(term),folded,upper:upperTicker(term),ticker:tickerKey(term),terms:canon(term).split(/[^\p{L}\p{N}]+/gu).filter(s=>s.length>=2)};
}

// These exact source venues are sometimes the only venue reported even when
// the input denotes a narrower market. Never return the first parent match
// pretending it is the requested segment.
const segments={KQ:['KOSDAQ','XKRX',true],TWO:['Taipei Exchange','XTAI',true],KS:['KOSPI','XKRX',false],TW:['Taiwan Stock Exchange','XTAI',false]};
const hkSig=(term,venue)=>['XHKG','HKEX'].includes(venue)&&/^\d{1,5}$/.test(term)?term.replace(/^0+/,''):'';

// Parse one physical document incrementally: no second 225k-row copy while
// transforming a directory. RFC-style quoting, escaped quotes and embedded
// line breaks are supported. Refuse malformed/oversized records explicitly.
export function visitRows(raw,sep,limit,visit){
  if(typeof raw!=='string'||typeof sep!=='string'||sep.length!==1)throw new MarketError('format','Expected textual data.');
  let i=raw.charCodeAt(0)===0xfeff?1:0,count=0;
  while(i<raw.length){
    const row=[],start=i;
    for(;;){
      if(row.length>=128)throw new MarketError('size','Too many columns in this source.');
      let cell;
      if(raw[i]==='"'){
        let from=++i,parts=null;
        for(;;){
          const j=raw.indexOf('"',i);
          if(j<0)throw new MarketError('format','Incomplete quoted source data.');
          if(j-start>65536)throw new MarketError('size','A source row exceeds the size limit.');
          if(raw[j+1]==='"'){(parts??=[]).push(raw.slice(from,j),'"');i=j+2;from=i;continue;}
          cell=parts?(parts.push(raw.slice(from,j)),parts.join('')):raw.slice(from,j);
          i=j+1;break;
        }
        if(i<raw.length && raw[i]!==sep && raw[i]!=='\r' && raw[i]!=='\n')throw new MarketError('format','Malformed quoted field in the source data.');
      }else{
        const from=i;
        while(i<raw.length && raw[i]!==sep && raw[i]!=='\r' && raw[i]!=='\n'){
          if(raw[i]==='"')throw new MarketError('format','Malformed quoted field in the source data.');
          i++;
          if(i-start>65536)throw new MarketError('size','A source row exceeds the size limit.');
        }
        cell=raw.slice(from,i);
      }
      row.push(cell);
      if(raw[i]===sep){i++;continue;}
      if(raw[i]==='\r'){i++;if(raw[i]==='\n')i++;}else if(raw[i]==='\n')i++;
      break;
    }
    if(row.some(c=>c.length)){
      if(++count>limit)throw new MarketError('size','Too many rows in this source.');
      visit(row);
    }
  }
}
export function parseRows(raw,sep=',',limit=350000){const rows=[];visitRows(raw,sep,limit,r=>rows.push(r));return rows;}

const S=0,N=1,C=2,X=3,M=4,COUNTRY=5,K=6,TK=7,NK=8,UP=9;
function rowOf(symbol,name,currency,exchange,mic,country,kind){
  if(!validTicker(symbol)||!validText(name)||!validVenue(exchange)||typeof mic!=='string'||typeof currency!=='string'||!/^[a-z0-9]{4}$/i.test(mic??'')||
    !/^[a-z]{3}$/i.test(currency??'')||!stockTypes.has(kind))return null;
  return [symbol,name,currency,exchange,mic.toUpperCase(),validText(country)?country:'',kind,tickerKey(symbol),nameKey(name),upperTicker(symbol)];
}
function badRecord(s,n,x,m,k){
  return validText(s)&&validText(n)&&validText(x)&&validText(m)?
    [s,n,'',x,m,'',k,tickerKey(s),nameKey(n),upperTicker(s)]:null;
}
const rowCompare=(a,b)=>comparison(a[UP],b[UP])||comparison(a[M],b[M])||comparison(a[C],b[C])||comparison(a[S],b[S]);
const eqIdentity=(a,b)=>a[UP]===b[UP]&&a[M]===b[M]&&a[C]===b[C];
const sameFields=(a,b)=>a[S]===b[S]&&a[N]===b[N]&&a[X]===b[X]&&a[K]===b[K]&&a[COUNTRY]===b[COUNTRY];

export function unpackDirectory(csv,kind,asOf=Date.now()){
  if(kind!=='stocks'&&kind!=='etf')throw new MarketError('query','Unknown reference directory.');
  if(typeof csv!=='string'||csv.length>50_331_648)throw new MarketError('size','Reference source exceeds the directory size limit.');
  if(/^\s*\{/.test(csv)){
    // Some upstream throttles are JSON inside HTTP 200, even on a CSV route.
    // Do not turn that into a fake empty CSV or expose upstream response text.
    if(csv.length>65536)throw new MarketError('format','Expected a reference directory.');
    let body;try{body=JSON.parse(csv);}catch{throw new MarketError('format','Expected a reference directory.');}
    if(body?.status==='error'||Number.isInteger(body?.code)){
      const code=Number(body.code)||400;throw providerFailure(code,code===429?retryAt(null,asOf):0);
    }
    throw new MarketError('format','Expected a stock or ETF reference directory.');
  }
  let ix,headerLen=0,rawRows=0,skipped=0,excluded=0;
  const rows=[],unidentified=[],strings=new Map();
  const intern=s=>{let v=strings.get(s);if(v===undefined){v=s;strings.set(s,s);}return v;};
  visitRows(csv,';',650001,raw=>{
    if(!ix){
      ix=['symbol','name','currency','exchange','mic_code','country','type'].map(k=>raw.indexOf(k));headerLen=raw.length;
      if(new Set(raw).size!==raw.length||ix.slice(0,6).some(n=>n<0)||(kind==='stocks'&&ix[6]<0))throw new MarketError('format','The reference directory is missing required fields.');
      return;
    }
    rawRows++;if(raw.length!==headerLen)throw new MarketError('format','A reference directory row has the wrong number of columns.');
    const s=raw[ix[S]],n=raw[ix[N]],c=raw[ix[C]],x=raw[ix[X]],m=raw[ix[M]],co=raw[ix[COUNTRY]],k=kind==='etf'?'ETF':raw[ix[K]];
    if(!stockTypes.has(k)){excluded++;return;} // a separately labeled derivative is not an issuer's stock
    const r=rowOf(s,n,c,x,m,co,k);
    if(!r){
      skipped++;const rejected=badRecord(s,n,x,m,k);
      if(rejected&&unidentified.length<10000)unidentified.push(rejected);
      return;
    }
    for(const j of [C,X,M,COUNTRY,K])r[j]=intern(r[j]);
    rows.push(r);
  });
  if(!ix||!rawRows||!rows.length)throw new MarketError('empty','This directory contains no identifiable stock or ETF listings.');
  return {kind,rows,rawRows,skipped,excluded,unidentified,asOf};
}
const packedToItem=r=>instrument('twelve',r[S],r[N],r[X],r[M],r[COUNTRY],r[C],r[K]);
const keepKind=(r,filter)=>filter==='all'||(filter==='etfs'?r[K]==='ETF':r[K]!=='ETF');
const validFilter=f=>['all','stocks','etfs'].includes(f)?f:'all';
const tag=Symbol('prepared market directory');
export function prepareDirectory(groups){
  const all=[],unknown=[];let skipped=0,rawRows=0;const bad=[];
  for(const g of groups){for(const row of g.rows)all.push(row);for(const r of g.unidentified??[])unknown.push(r);skipped+=g.skipped??0;rawRows+=g.rawRows??g.rows.length;}
  all.sort(rowCompare);
  const stocks=[],etfs=[];let duplicates=0,write=0;
  for(let i=0;i<all.length;){
    const first=all[i];let j=i+1,conflict=false;
    for(;j<all.length&&eqIdentity(first,all[j]);j++){if(!sameFields(first,all[j]))conflict=true;}
    if(conflict){for(let z=i;z<j;z++)bad.push(all[z]);}
    else {duplicates+=j-i-1;all[write++]=first;(first[K]==='ETF'?etfs:stocks).push(first);}
    i=j;
  }
  all.length=write;
  const kinds=new Set(groups.map(g=>g.kind));
  return {[tag]:true,all,stocks,etfs,complete:kinds.has('stocks')&&kinds.has('etf'),unidentified:unknown,conflicts:bad,skipped,duplicates,rawRows,last:null};
}
const prepared=groups=>groups?.[tag]?groups:prepareDirectory(groups);
function rank(row,q){
  if(!sameVenue(row[X],row[M],q.venue,q.suffix))return -1;
  if(row[UP]===q.upper)return 0;
  if(q.literal)return -1;
  if(row[TK]===q.ticker)return 1;
  if(q.venue||q.literal)return -1; // An EXCHANGE:TICKER search cannot resolve to a neighboring ticker.
  if(row[NK]===q.folded)return 2;
  if(row[TK].startsWith(q.ticker))return 3;
  if(row[NK].startsWith(q.folded))return 4;
  if(q.folded.length>=3&&row[NK].includes(q.folded))return 5;
  if(q.terms.length>=2&&q.terms.every(t=>row[NK].includes(t)))return 6;
  return -1;
}
// Only references are sorted (lazily, once per prepared snapshot). A qualified
// lookup finds the equal punctuation-key range instead of scanning every listing.
function qualifiedRows(v,q){
  const index=v.byTicker??=v.all.slice().sort((a,b)=>comparison(a[TK],b[TK])||rowCompare(a,b));
  let lo=0,hi=index.length;
  while(lo<hi){const mid=lo+Math.floor((hi-lo)/2);if(index[mid][TK]<q.ticker)lo=mid+1;else hi=mid;}
  const rows=[];for(let i=lo;i<index.length&&index[i][TK]===q.ticker;i++)if(rank(index[i],q)>=0)rows.push(index[i]);
  return rows;
}
function pageOf(rows,page,pageSize,extra){
  const size=Number.isFinite(pageSize)?Math.max(1,Math.min(100,Math.trunc(pageSize))):30;
  const total=rows.length,p=Math.max(0,Math.min(Math.floor(Number(page)||0),Math.max(0,Math.ceil(total/size)-1)));
  const items=rows.slice(p*size,(p+1)*size).map(packedToItem);
  if(items.some(i=>i==null))throw new MarketError('integrity','A directory identifier could not be represented safely.');
  return {items,total,page:p,pageSize:size,...extra};
}
export function browseDirectory(groups,filter='all',page=0,pageSize=30){
  const v=prepared(groups);filter=validFilter(filter);
  const result=pageOf(v[filter],page,pageSize,{duplicates:v.duplicates,unresolved:[...v.unidentified,...v.conflicts].filter(r=>keepKind(r,filter)).length});
  const notice=[result.items.some(x=>x.mic==='XNZE')?nzxNote:'',tpexNote(result.items,null)].filter(Boolean).join(' ');if(notice)result.warning=notice;return result;
}
export function searchDirectory(groups,raw,page=0,pageSize=30,filter='all'){
  const v=prepared(groups),q=parseQuery(raw);filter=validFilter(filter);
  const key=JSON.stringify([q.term.toLowerCase(),q.venue,q.suffix,filter]);
  let last=v.last;
  if(last?.key!==key){
    const rejected=[...v.unidentified,...v.conflicts];
    let unresolved=0,rows=[],warning=null,literalSeen=false;
    if(q.venue||q.literal){
      const pool=qualifiedRows(v,q),bad=rejected.filter(r=>rank(r,q)>=0);
      // A reported literal is not its punctuation alias. Decide across all
      // instrument types before filtering; an ETF tab must not resurrect a
      // different ticker when the requested literal is a stock or unresolved.
      literalSeen=pool.some(r=>r[UP]===q.upper)||bad.some(r=>r[UP]===q.upper);
      const selected=literalSeen?pool.filter(r=>r[UP]===q.upper):pool;
      unresolved=bad.filter(r=>(!literalSeen||r[UP]===q.upper)&&keepKind(r,filter)).length;
      if(!literalSeen&&selected.length&&(bad.length||new Set(selected.map(r=>r[S])).size!==1)){
        warning='The requested ticker punctuation is ambiguous. Search the exact spelling from the source.';
      }else{
        rows=selected.filter(r=>keepKind(r,filter));
        if(!literalSeen&&rows.length)warning='The source writes '+q.term+' as '+rows[0][S]+'. The listing keeps its source spelling.';
      }
    }else{
      const tiers=Array.from({length:7},()=>[]);
      for(const row of v[filter]){const n=rank(row,q);if(n>=0)tiers[n].push(row);}
      unresolved=rejected.filter(r=>keepKind(r,filter)&&rank(r,q)>=0).length;
      rows=tiers.flat();
    }
    const significant=hkSig(q.term,q.venue);
    if(significant&&!rows.length&&!unresolved&&!literalSeen){
      // Check across BOTH kinds even for a filtered tab. Another spelling
      // belonging to an ETF is still not the same stock.
      const eq=r=>r[M]==='XHKG'&&hkSig(r[S],'XHKG')===significant;
      const candidates=v.all.filter(eq),spellings=new Set(candidates.map(r=>r[S]));
      const uncertain=rejected.filter(eq).length;
      if(spellings.size===1&&!uncertain&&v.complete){
        const spelling=candidates[0][S];
        rows=candidates.filter(r=>keepKind(r,filter));
        if(rows.length)warning='HKEX code '+q.term+' is written '+spelling+' in this directory. The listing keeps its source spelling.';
      } else if(spellings.size>1||uncertain){
        warning='This HKEX code has ambiguous zero-padded spellings. Search the exact code as written by the source.';
        unresolved+=uncertain;
      } else if(spellings.size===1){
        warning='Only part of the directory is available. To inspect the separately confirmed spelling, search XHKG:'+candidates[0][S]+'.';
      }
    }
    const segment=segments[q.suffix];
    if(segment){
      const [label,reported,narrower]=segment;
      if(narrower&&!rows.length&&v[filter].some(r=>r[M]===reported&&r[UP]===q.upper)){
        warning='The source reports '+reported+':'+q.term+', but does not confirm '+label+'. Search that exact reported listing separately.';
      }else if(!narrower&&rows.length){
        warning='These records use the source\'s '+reported+' venue. Its data does not independently confirm the '+label+' segment.';
      }
    }
    if(q.venue&&v.unidentified.some(r=>r[UP]===q.upper&&!/^[A-Z0-9]{4}$/i.test(r[M])&&(!r[X]||r[X].toUpperCase()===q.venue)&&keepKind(r,filter)))warning=[warning,noVenueNote].filter(Boolean).join(' ');
    if(q.literal&&!rows.length)warning=[warning,dottedNote].filter(Boolean).join(' ');
    if(['XNZE','NZX'].includes(q.venue)){if(!rows.length)warning=[warning,'This provider did not confirm XNZE:'+q.term+'; that is not proof the listing is absent.'].filter(Boolean).join(' ');warning=[warning,nzxNote].filter(Boolean).join(' ');}
    last=v.last={key,rows,unresolved,warning};
  }
  const result=pageOf(last.rows,page,pageSize,{duplicates:v.duplicates,unresolved:last.unresolved,warning:last.warning});
  if(result.items.some(x=>x.mic==='XNZE')&&!result.warning?.includes('https://www.nzx.com/markets/NZSX'))result.warning=[result.warning,nzxNote].filter(Boolean).join(' ');
  const tw=tpexNote(result.items,q);if(tw)result.warning=[result.warning,tw].filter(Boolean).join(' ');return result;
}
function quickRows(data,venue='',exact='',suffix='',literalOnly=false,capped=false){
  if(!Array.isArray(data?.data))throw new MarketError('format','The listing source did not return results.');
  const literal=!!exact&&data.data.some(o=>o&&typeof o.symbol==='string'&&upperTicker(o.symbol)===upperTicker(exact)&&stockTypes.has(o.instrument_type||o.type)&&sameVenue(o.exchange||'',o.mic_code||'',venue,suffix));
  const rows=[];let rejected=0;let eligible=0;
  for(const o of data.data){
    if(!o||typeof o!=='object'){rejected++;continue;}
    const kind=o.instrument_type||o.type;
    if(!kind){rejected++;continue;}if(!stockTypes.has(kind))continue;
    if(venue&&!sameVenue(o.exchange||'',o.mic_code||'',venue,suffix))continue;
    if(exact&&(typeof o.symbol!=='string'||((literalOnly||literal)?upperTicker(o.symbol)!==upperTicker(exact):tickerKey(o.symbol)!==tickerKey(exact))))continue;
    eligible++;const row=rowOf(o.symbol,o.instrument_name??o.name??'',o.currency,o.exchange,o.mic_code,o.country??'',kind);
    if(row)rows.push(row);else rejected++;
  }
  const view=prepareDirectory([{rows,skipped:rejected}]);
  if(!view.all.length&&rejected&&(!eligible||rejected>=eligible))throw new MarketError('integrity','Listing source returned incomplete identity data, not a confirmed empty result.');
  // The provider determines suggestion relevance. The full catalog is sorted
  // separately for deterministic browsing; duplicates cannot reorder suggestions.
  const allowed=new Set(view.all);const items=rows.filter(r=>allowed.has(r)).map(packedToItem);
  if(items.some(i=>i==null))throw new MarketError('integrity','A listing identifier could not be represented safely.');
  const unresolved=rejected+view.conflicts.length;
  if(exact&&!literal&&items.length&&(unresolved||capped||new Set(items.map(i=>i.symbol)).size!==1)){
    return {items:[],unresolved,warning:'These suggestions cannot confirm a unique ticker spelling. Search the full directory or enter the exact source spelling.'};
  }
  return {items,unresolved};
}
export function parseSuggestions(data,venue=''){return quickRows(data,venue.toUpperCase()).items;}
export async function suggestions(raw,{signal,fetcher}={}){
  const {term,venue,suffix,literal}=parseQuery(raw),u=new URL('symbol_search',TD);
  u.searchParams.set('symbol',term);u.searchParams.set('outputsize','120');
  const data=await fetchSource(u,{signal,fetcher});
  const found=quickRows(data,venue,(venue||literal)?term:'',suffix,literal,data?.data?.length>=120);let warning=found.warning??(literal&&!found.items.length?dottedNote:null);
  const segment=segments[suffix];
  if(segment){
    const [label,reported,narrower]=segment;
    if(narrower&&!found.items.length&&data.data.some(o=>o&&typeof o.symbol==='string'&&upperTicker(o.symbol)===upperTicker(term)&&o.mic_code===reported))
      warning='The source reports '+reported+':'+term+', but does not confirm '+label+'. Search that exact reported listing separately.';
    else if(!narrower&&found.items.length)
      warning='These records use the reported '+reported+' venue; the '+label+' segment is not independently confirmed.';
  }
  if(!warning&&hkSig(term,venue)&&!found.items.length)warning='Quick suggestions did not confirm this HKEX spelling. Load the full directory to compare zero-padded codes.';
  if(venue&&data.data.some(o=>o&&typeof o.symbol==='string'&&upperTicker(o.symbol)===upperTicker(term)&&!o.mic_code&&(!o.exchange||String(o.exchange).toUpperCase()===venue)&&stockTypes.has(o.instrument_type||o.type)))warning=[warning,noVenueNote].filter(Boolean).join(' ');
  if(['XNZE','NZX'].includes(venue)||found.items.some(x=>x.mic==='XNZE')){if(!found.items.length)warning=[warning,'This provider did not confirm XNZE:'+term+'; that is not proof the listing is absent.'].filter(Boolean).join(' ');warning=[warning,nzxNote].filter(Boolean).join(' ');}
  const tw=tpexNote(found.items,{venue,term});if(tw)warning=[warning,tw].filter(Boolean).join(' ');
  return {...found,warning,capped:data.data.length>=120};
}
export async function exactStocks(raw,{signal,fetcher}={}){
  const {term,venue,suffix,literal}=parseQuery(raw),u=new URL('stocks',TD);
  if(!validTicker(term))throw new MarketError('query','Enter a ticker for an exact stock lookup.');
  u.searchParams.set('symbol',term);
  const data=await fetchSource(u,{signal,fetcher});return quickRows(data,venue,term,suffix,literal).items;
}
export function parsePairs(raw){
  if(!Array.isArray(raw))throw new MarketError('format','Coinbase returned an invalid product list.');
  const pairs=[],seen=new Set();
  for(const p of raw){if(p?.status!=='online'||p.trading_disabled===true||!p.base_currency||!p.quote_currency||p.id!==p.base_currency+'-'+p.quote_currency)continue;
    const i=instrument('coinbase',p.id,p.display_name||p.id,'Coinbase Exchange','','',p.quote_currency,'Crypto spot');if(i&&!seen.has(i.id)){pairs.push(i);seen.add(i.id);}}
  if(!pairs.length)throw new MarketError('empty','Coinbase reported no available trading pairs.');return pairs;
}
export const getPairs=async(opts={})=>parsePairs(await fetchSource(new URL('products',CB),{maxBytes:4_000_000,...opts}));
export function filterPairs(pairs,q){
  const t=canon(q||'');return (pairs??[]).filter(i=>!t||canon(i.symbol).includes(t)||canon(i.name).includes(t));
}
