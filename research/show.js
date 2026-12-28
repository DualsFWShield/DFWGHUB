const fs=require('fs');
const j=JSON.parse(fs.readFileSync('research/ghub-app-summary.json','utf8'));
const n=j.summary.normalized_result;
console.log('artifact:',JSON.stringify(n.artifact,null,1).slice(0,3000));
console.log('coverage:',JSON.stringify(n.coverage,null,1).slice(0,2500));
console.log('summary:',JSON.stringify(n.summary,null,1).slice(0,12000));
