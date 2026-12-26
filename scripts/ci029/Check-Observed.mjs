// Packaged, isolated smoke test. Never send a business write.
import fs from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import assert from 'node:assert/strict';
import {hash} from './business-rpc.mjs';
const [dir,q,account]=process.argv.slice(2);
const load=f=>JSON.parse(fs.readFileSync(f,'utf8').replace(/^\uFEFF/,''));
const {url,username,password}=load(account);
const file=path.resolve(q,'inventory.mcp.json');
const app=path.resolve(dir,'AgentOS-Studio.exe'),biz=path.resolve(dir,'AgentOS-Business.exe');
const invoke=(bin,args,input='',env=process.env,expected=0)=>{
 const p=spawnSync(bin,args,{input,env,windowsHide:true,encoding:'utf8',timeout:65000,maxBuffer:4*1024*1024});
 assert(!p.stdout?.includes(password)&&!p.stdout?.includes(username));
 assert.equal(p.status,expected,p.stderr?.slice(0,150));
 return p.stdout.trim();
};
const preview=JSON.parse(invoke(app,['--api','business.preview','--stdin'],JSON.stringify({path:file})));
assert(preview.ok);
const pack=load(file);
const config=preview.result.config.mcpServers['agentos-business'];
assert.equal(config.command.toLowerCase(),biz.toLowerCase());
assert.deepEqual(config.args,['serve','--pack',file,'--digest',hash(fs.readFileSync(file))]);
assert(!preview.result.pack.tools.some(t=>t.steps));
const work=path.join(q,'packaged');fs.mkdirSync(work);
const out=path.join(work,'regenerated.json');
const compile=JSON.parse(invoke(biz,['compile','--trace',path.join(q,'trace.json'),'--recipe',path.join(q,'recipe.json'),'--out',out]));
assert.equal(compile.digest,preview.result.digest);
assert.deepEqual(load(out),pack);
const obs=invoke(biz,['observe','--url',url,'--out',path.join(work,'root.json')],JSON.stringify({op:'home',phase:'login'})+'\n{"op":"finish"}\n');
const views=obs.split(/\r?\n/).map(l=>JSON.parse(l));
assert(views[0].ok&&views[0].view.tree.includes('Login')&&views.at(-1).closed);
const db=load(path.join(q,'independent','result.json'));
const commands=[{id:1,method:'initialize',params:{protocolVersion:'2025-06-18',capabilities:{},clientInfo:{name:'qa',version:'0.5.0'}}},
 {method:'notifications/initialized'},{id:2,method:'tools/list'},
 {id:3,method:'tools/call',params:{name:'inventory.inspect',arguments:{item:db.after.name}}},
 {id:4,method:'tools/call',params:{name:'inventory.recount',arguments:{item:db.after.name,previous:'5',quantity:'6',_operation:'PREVIEW-ONLY'}}}];
const input=commands.map(r=>JSON.stringify({jsonrpc:'2.0',...r})).join('\n')+'\n';
const raw=invoke(config.command,config.args,input,{...process.env,AGENTOS_WEB_USER:username,AGENTOS_WEB_PASSWORD:password});
const frames=raw.split(/\r?\n/).map(x=>JSON.parse(x));
assert.deepEqual(frames.map(f=>f.id),[1,2,3,4]);
assert.deepEqual(frames[1].result.tools.map(t=>t.name),pack.tools.map(t=>t.name));
const read=frames[2].result.structuredContent,plan=frames[3].result.structuredContent;
fs.writeFileSync(path.join(work,'response.jsonl'),raw+'\n');
assert.equal(read.status,'ACK',read.reason);assert.equal(read.observed.length,0);
assert.equal(read.reads[0].value.count,db.after.count);assert.equal(Number(read.reads.at(-1).value),db.after.quantity);
assert(plan.warning.includes('整表单')&&!plan.sent&&plan.status==='PREVIEW');
invoke(config.command,[...config.args.slice(0,-1),'0'.repeat(64)],input,process.env,1);
const receipt={status:'PASS',engine:frames[0].result.serverInfo,compiled:compile,observed:views.at(-1),tools:preview.result.pack.tools.map(t=>[t.name,t.stepCount]),quantity:read.reads.at(-1).value,count:read.reads[0].value.count,wrongDigestRefused:true,bulkFieldWarning:plan.warning,loginEffects:read.loginRequests};
fs.writeFileSync(path.join(work,'checks.json'),JSON.stringify(receipt,null,2));console.log(JSON.stringify(receipt));
