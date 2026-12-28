const fs=require('fs');
const buf=fs.readFileSync('research/analyze-ghub-app.json');
let text;
if(buf[0]===0xFF&&buf[1]===0xFE) text=buf.slice(2).toString('utf16le');
else text=buf.toString('utf8');
const start=text.indexOf('{"rea_progress"');
let summary=null;
const lines=text.replace(/\r/g,'').split('\n');
for(const line of lines){
  const s=line.trim();
  if(!s.startsWith('{')) continue;
  try{const o=JSON.parse(s); if(o.rea_progress) continue; summary=o;}catch{}
}
if(!summary){console.log('no summary');process.exit(0);}
fs.writeFileSync('research/ghub-app-summary.json',JSON.stringify(summary,null,2));
console.log('top keys:',Object.keys(summary).join(', '));
const walk=(o,d,pre)=>{ if(d>2||o===null) return; if(Array.isArray(o)){console.log(pre+'[array '+o.length+']'); return;} if(typeof o==='object'){for(const k of Object.keys(o)){const v=o[k]; const t=Array.isArray(v)?'array('+v.length+')':typeof v; let extra=''; if(typeof v==='string') extra=' = '+v.slice(0,140).replace(/\n/g,' '); else if(typeof v==='number'||typeof v==='boolean') extra=' = '+v; console.log(pre+k+': '+t+extra); if(typeof v==='object'&&v&&!Array.isArray(v)) walk(v,d+1,pre+'  ');}}};
walk(summary,0,'');
