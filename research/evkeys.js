const fs=require('fs');
const j=JSON.parse(fs.readFileSync('research/ghub-app-evidence.json','utf8'));
const g=j.records[0].normalized_result.graph;
for(const kind of ['endpoint','context-bridge-api','electron-renderer','electron-main','package','javascript-asset','source-module','javascript-module']){
  const arr=g.nodes.filter(n=>n.kind===kind);
  console.log('== '+kind+' ('+arr.length+') ==');
  for(const n of arr.slice(0,40)){
    const obs=n.observations||[];
    console.log('-',JSON.stringify(n.identity.key||n.identity).slice(0,220), obs.length? '| '+JSON.stringify(obs[0]).slice(0,260):'');
  }
}
const chans=g.nodes.filter(n=>n.kind==='ipc-channel'&&n.identity.namespace==='electron-inferred-ipc-channel').map(n=>n.identity.key[n.identity.key.length-1]);
console.log('literal channels:',JSON.stringify([...new Set(chans)]));
