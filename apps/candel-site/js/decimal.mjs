/* Candel - Copyright (C) 2026 MahanYTT. Displayed/exported observations never regain fabricated precision. */
const numberPattern=/^([+-]?)(?:(\d+)(?:\.(\d*))?|\.(\d+))(?:[eE]([+-]?\d+))?$/;
export function decimal(value){
  if(typeof value==='number'&&!Number.isSafeInteger(value)&&(!Number.isFinite(value)||Math.abs(value)>Number.MAX_SAFE_INTEGER))return null;
  if(typeof value!=='number'&&typeof value!=='string')return null;const raw=String(value).trim();if(!raw||raw.length>100)return null;
  const m=numberPattern.exec(raw);if(!m)return null;const exponent=Number(m[5]||0);if(!Number.isInteger(exponent)||Math.abs(exponent)>100)return null;
  const fraction=m[3]??m[4]??'',digits=(m[2]||'0')+fraction;if(digits.length>64)return null;
  const approx=Number(raw);if(!Number.isFinite(approx))return null;
  const signed=(m[1]==='-'?'-':'')+digits;return {raw,approx,units:BigInt(signed),scale:fraction.length-exponent};
}
export function compareDecimals(a,b){const s=Math.max(a.scale,b.scale),aVal=a.units*10n**BigInt(s-a.scale),bVal=b.units*10n**BigInt(s-b.scale);return aVal>bVal?1:aVal<bVal?-1:0;}
const hasSource=JSON.parse('123',(_k,_v,c)=>c?.source)==='123';
export function parseFinancialJson(text){
  if(hasSource)return JSON.parse(text,(_k,v,c)=>typeof v==='number'?c.source:v);
  // Older JS runtimes cannot recover a JSON number spelling from the parsed double.
  // Validate normal JSON first, then quote only number tokens outside JSON strings.
  JSON.parse(text);return JSON.parse(text.replace(/"(?:\\[\s\S]|[^"\\])*"|-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?/g,token=>token[0]==='"'?token:'"'+token+'"'));
}
export function observed(b,k){if(!b)return null;if(b.raw&&Object.hasOwn(b.raw,k))return b.raw[k];return b[k]==null?null:String(b[k]);}
