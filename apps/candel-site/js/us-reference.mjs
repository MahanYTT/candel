/* Candel. AGPL-3.0-or-later. User-selected file metadata, never a quote feed.
 * The file has no currency, external authentication, or observation about a stock price.
 * Always preserve the source's symbol (including "$"), original name and reported time. */
const A='Symbol|Security Name|Market Category|Test Issue|Financial Status|Round Lot Size|ETF|NextShares';
const B='ACT Symbol|Security Name|Exchange|CQS Symbol|ETF|Round Lot Size|Test Issue|NASDAQ Symbol';
const nasdaq={Q:['XNGS','NASDAQ'],G:['XNMS','NASDAQ'],S:['XNCM','NASDAQ']};
const other={A:['XASE','NYSE American'],N:['XNYS','NYSE'],P:['ARCX','NYSE Arca'],Z:['BATS','Cboe BZX'],V:['IEXG','Investors Exchange'],F:['TXSE','Texas Stock Exchange']};
export const US_IMPORT_PREFIX='Imported NasdaqTrader file';
const fail=msg=>{throw new Error(msg);};
function fileTime(raw){
 const m=/^File Creation Time:\s*(\d{2})(\d{2})(\d{4})(\d{2}):(\d{2})(\|+)$/.exec(raw);
 if(!m)fail('Missing or invalid NasdaqTrader file-creation footer; a partial file was not installed.');
 const [,mo,dy,yr,hh,mm]=m,s=yr+'-'+mo+'-'+dy+'T'+hh+':'+mm;
 const t=Date.parse(s+':00Z');if(+yr<1900||!Number.isFinite(t)||new Date(t).toISOString().slice(0,16)!==s)fail('Invalid file-creation calendar date.');
 return s.replace('T',' ');
}
export const usFileIdentifier=s=>typeof s==='string'&&s.length>0&&s.length<=64&&s===s.trim()&&!s.startsWith('/')&&!s.endsWith('/')&&!s.includes('//')&&/[A-Za-z0-9]/.test(s)&&/^[A-Za-z0-9.^_ $&@!+/'=-]+$/.test(s);
// When-issued Nasdaq aliases can contain #; this never expands paid symbol syntax.
export const usFileSpelling=s=>typeof s==='string'&&/[A-Za-z0-9]/.test(s)&&usFileIdentifier(s.replaceAll('#','_'));
const allowedName=s=>s.length>0&&s.length<=512&&!/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/u.test(s);
const wrong=new Set(['warrant','warrants','right','rights','unit','units','note','notes','bond','bonds','debenture','debentures','preferred','preference']);
function category(etf,name){if(etf==='Y')return ['etf','ETF'];
 const tokens=name.toLowerCase().split(/[^a-z]+/).filter(Boolean);
 const id=' '+tokens.join(' ')+' ';
 if(id.includes(' when issued ')||id.includes(' when distributed '))return ['conditional','Conditional issue (security name)'];
 if(tokens.some(t=>wrong.has(t)))return ['unclassified','Non-ETF issue'];
 return [' common stock ',' common stocks ',' ordinary share ',' ordinary shares ',' common share ',' common shares ',' american depositary share ',' american depositary shares ',' american depositary receipt ',' american depositary receipts ',' american depository share ',' american depository shares ',' american depository receipt ',' american depository receipts '].some(k=>id.includes(k))?['stock','Stock (security name)']:['unclassified','Non-ETF issue'];
}
export function parseUsReference(input){
 if(typeof input!=='string'||input.length>8388608||new TextEncoder().encode(input).length>8388608)fail('Choose a NasdaqTrader text file up to 8 MiB.');
 const lines=input.replace(/^\uFEFF/,'').trimEnd().split(/\r?\n/);const hdr=lines.shift();
 if(lines.length<2||lines.length>100002||!([A,B].includes(hdr)))fail('Expected nasdaqlisted.txt or otherlisted.txt with its original header and footer.');
 const createdLocal=fileTime(lines.pop());const listed=hdr===A,scope=listed?'Imported Nasdaq-listed directory':'Imported other-exchange directory';
 const map=new Map();let rawRows=0,excludedTest=0,unmapped=0,conflicts=0;
 for(const line of lines){
  if(!line.trim())continue;rawRows++;
  const f=line.split('|');if(f.length!==8){unmapped++;continue;}
  const symbol=f[0].trim(),name=f[1].trim(),venue=(listed?nasdaq:other)[f[2]],etf=f[listed?6:4],test=f[listed?3:6];
  if(test==='Y'){excludedTest++;continue;}
  if(test!=='N'||!Array.isArray(venue)||!usFileIdentifier(symbol)||!allowedName(name)||!['N','Y'].includes(etf)){unmapped++;continue;}
  const [mic,exchange]=venue,[kind,type]=category(etf,name);
  const aliases=[...new Set((listed?[]:[f[3],f[7]]).map(x=>x.trim()).filter(x=>x!==symbol&&usFileSpelling(x)))].sort();
  const id=mic+'\x1f'+symbol.toUpperCase(),candidate={provider:'reference',symbol,name,mic,exchange,currency:null,type,kind,source:US_IMPORT_PREFIX+' | '+scope,fileCreated:createdLocal,aliases};
  if(!map.has(id)){map.set(id,candidate);continue;}
  const old=map.get(id);
  if(old&&(old.symbol!==symbol||old.name!==name||old.kind!==kind||JSON.stringify(old.aliases)!==JSON.stringify(aliases))){map.set(id,null);conflicts++;}
 }
 const cmp=(a,b)=>a<b?-1:a>b?1:0;
 const rows=[...map.values()].filter(Boolean).sort((a,b)=>cmp(a.symbol,b.symbol)||cmp(a.mic,b.mic));
 if(!rows.length)fail('The file has no identifiable non-test listings. The previous index was not changed.');
 return {scope,createdLocal,rows,rawRows,excludedTest,unmapped,conflicts};
}
