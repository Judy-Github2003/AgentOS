import fs from 'node:fs';
import {spawnSync} from 'node:child_process';
import path from 'node:path';
import assert from 'node:assert/strict';
import {hash} from './business-rpc.mjs';
const [dir,qa,accounts]=process.argv.slice(2);
const exe=path.join(dir,'AgentOS-Studio.exe'),bin=path.join(dir,'AgentOS-Business.exe');
const opts={encoding:'utf8',windowsHide:true,timeout:25000};
const [user]=JSON.parse(fs.readFileSync(accounts));
assert.equal(user.username,'aosowner');
const r=await fetch('http://127.0.0.1:18463/api/v1/login',{method:'POST',redirect:'error',headers:{'content-type':'application/json'},body:JSON.stringify(user)});
const {token}=await r.json();assert(token);
const report=[];
for(const item of ['vikunja.pack.json','holdout/holdout.pack.json','repair/new.pack.json']){
 const file=path.join(qa,item);
 const p=spawnSync(exe,['--api','business.preview','--stdin'],{...opts,input:JSON.stringify({path:file})});
 assert.equal(p.status,0);const preview=JSON.parse(p.stdout).result;
 const b=preview.config.mcpServers['agentos-business'];
 assert.equal(path.resolve(b.command).toLowerCase(),path.resolve(bin).toLowerCase());
 assert.deepEqual(b.args,['serve','--pack',file,'--digest',hash(fs.readFileSync(file))]);
 const commands=[{id:1,method:'initialize',params:{protocolVersion:'2025-06-18'}},{method:'notifications/initialized'},{id:2,method:'tools/list'}];
 if(item==='vikunja.pack.json')commands.push({id:3,method:'tools/call',params:{name:'task.list',arguments:{query_filter:'done = false',query_per_page:50}}});
 const input=commands.map(x=>JSON.stringify({jsonrpc:'2.0',...x})).join('\n')+'\n';
 const c=spawnSync(b.command,b.args,{...opts,env:{...process.env,AGENTOS_BUSINESS_TOKEN:token},input});
 assert.equal(c.status,0);assert(!c.stdout.includes(token));
 const rows=c.stdout.trim().split('\n').map(s=>JSON.parse(s).result);
 const tools=rows[1].tools.map(t=>t.name);assert.deepEqual(tools,preview.pack.tools.map(t=>t.name));
 const bad=spawnSync(b.command,[...b.args.slice(0,-1),'0'.repeat(64)],{...opts,input});
 assert.equal(bad.status,1);assert(bad.stderr.includes('digest mismatch'));
 const row={item,digest:preview.digest,tools,wrongDigestRejected:true};
 if(rows[2]){
   const v=rows[2].structuredContent;assert.equal(v.status,'ACK');
   const project=JSON.parse(fs.readFileSync(path.join(qa,'flow01/results.json'))).project;
   row.tasks=v.data.filter(t=>t.project_id===project.id).map(t=>t.title).sort();
   assert.deepEqual(row.tasks,['需求确认','环境部署','客户验收'].sort());
 }
 report.push(row);
}
console.log(JSON.stringify(report,null,2));
