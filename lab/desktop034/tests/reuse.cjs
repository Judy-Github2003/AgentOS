// Windows integration, fresh profile, two independent process lifetimes. Only the fixture may be bound.
const fs=require("node:fs"), path=require("node:path"), assert=require("node:assert/strict");
const {spawn,spawnSync}=require("node:child_process");
const [studio,fixture,root]=process.argv.slice(2).map(p=>path.resolve(p));
fs.mkdirSync(root);
const env={...process.env,LOCALAPPDATA:root,AOS_FIXTURE_DELAY:'1'};
const opts={windowsHide:true,env,cwd:root};
const log=(name,data)=>fs.appendFileSync(path.join(root,'records.jsonl'),JSON.stringify({name,data})+'\n');
const rpc=spawn(studio,['--desktop-mcp'],opts),pending=new Map();
require("node:readline").createInterface({input:rpc.stdout}).on('line',s=>{
 const msg=JSON.parse(s); const handler=pending.get(msg.id);pending.delete(msg.id);handler(msg);
});
let seq=0;
const submit=(method,params)=>new Promise(resolve=>{
 const id=++seq;pending.set(id,resolve);
 rpc.stdin.write(JSON.stringify({method,params,id,jsonrpc:'2.0'})+'\n');
});
const call=async(name,args,expected)=>{
 const r=await submit('tools/call',{name:'desktop_'+name,arguments:args});
 assert.ok(r.result,JSON.stringify(r.error));const d=r.result.structuredContent;
 if(expected){assert.equal(r.result.isError,true);assert.equal(r.result.content[0].text,expected);log(name,expected);return}
 assert.ok(d,JSON.stringify(r));log(name,d);return d;
};
function worker(action,args={}){
 const child=spawnSync(studio,['--desktop-worker'],{...opts,timeout:15000,encoding:'utf8',input:JSON.stringify({action,args})});
 assert.equal(child.status,0);const r=JSON.parse(child.stdout);assert.ok(r.ok,JSON.stringify(r.error));return r.ok;
}
const wait=ms=>new Promise(r=>setTimeout(r,ms));
async function until(fn,ms=6500){
 const t=Date.now();do{if(await fn())return;await wait(40)}while(Date.now()-t<ms);throw Error("timeout");
}
let app;
async function bind(n){
 const cwd=path.join(root,'fixture'+n);fs.mkdirSync(cwd);
 app=spawn(fixture,[],{...opts,cwd,stdio:'ignore'});
 await until(()=>fs.existsSync(path.join(cwd,'hwnd.txt')));
 const id=Number(fs.readFileSync(path.join(cwd,'hwnd.txt'),'ascii'));
 const target=worker('list').windows.find(w=>w.id===id&&w.app===path.basename(fixture)&&w.title==='AgentOS · 隔离验证');
 assert.ok(target);
 const {session}=worker('bind',{id,key:target.key,allowActions:true});
 const view=await call('observe',{session});
 return {session,controls:view.controls,ledger:()=>fs.readFileSync(path.join(cwd,'ledger.txt'),'utf8').trim().split(/\r?\n/).filter(Boolean)};
}
async function main(){
 await submit("initialize",{protocolVersion:'2025-06-18',clientInfo:{name:"isolated",version:'1'},capabilities:{}});
 const a=await bind(1),session=a.session;
 const get=(name)=>a.controls.find(c=>c.label===name);
 assert.equal(get("SKU @ Token").action,'fill');
 assert.equal(get("固定库存").action,'guide');
 assert.equal(get('系统密码框')?.action,'guide');
 const text="TEST-靛蓝-035",steps=[{ref:get("SKU @ Token").ref,text},{ref:get('Alpha').ref,desired:true}];
 const preview=await call('preview',{session,steps});assert.equal(preview.steps[0].textLength,text.length);
 assert.ok(!JSON.stringify(preview).includes(text));
 const saved=worker('save',{session,name:'复用输入和开关',steps});log('saved',saved);
 assert.deepEqual(a.ledger(),[]);
 const first=await call('run',{session,operation:'first-run',steps});
 assert.equal(first.status,'verified');assert.deepEqual(a.ledger(),['SKU:'+text.length,'Alpha:True']);
 await call('stop',{session});app.kill();await wait(260);
 const b=await bind(2),current=b.session;
 const list=await call('recipes',{session:current});assert.ok(list.items.some(v=>v.id===saved.id));
 await call('run',{session:current,operation:'old-reference',steps},'stale_ref');
 const restored=worker('resolve',{session:current,id:saved.id});
 assert.equal(restored.steps[0].text,text);assert.notEqual(restored.steps[0].ref,steps[0].ref);
 await call("resolve",{session:current,id:saved.id},"provide_values");
 const resolved=await call("resolve",{session:current,id:saved.id,values:['AOS-RUN2']});
 assert.notEqual(resolved.steps[1].ref,steps[1].ref);
 assert.equal((await call('run',{session:current,operation:'second-run',steps:resolved.steps})).status,"verified");
 const control=label=>b.controls.find(c=>c.label===label);
 const job={session:current,operation:'two-steps'};
 const go=call('run',{...job,steps:[{ref:control('Finish').ref,expect:'Receipt'},{ref:control('Beta').ref,desired:true}]});
 await until(()=>b.ledger().includes('Finish'));
 await call("pause",job);await until(async()=> (await call('progress',{session:current})).stage==='paused');
 await wait(2050);assert.deepEqual(b.ledger(),['SKU:8','Alpha:True','Finish']);
 log("ledger-during-pause",b.ledger());
 await call('resume',job);const done=await go;assert.equal(done.status,'verified');assert.equal(done.steps.length,2);
 assert.deepEqual(b.ledger(),['SKU:8','Alpha:True','Finish','Beta:True']);log("ledger-after",b.ledger());
 const userJob={session:current,operation:'pause-local'};
 const dropping=call("run",{...userJob,steps:[{ref:control('Drop').ref,expect:'Absent'},{ref:control('Alpha').ref,desired:false}]});
 await until(()=>b.ledger().includes("Drop"));
 worker('pause',userJob);await until(async()=>(await call("progress",{session:current})).stage==="paused");
 await call('resume',userJob,'user_paused');
 assert.equal(worker("forget",{session:current,id:saved.id}).removed,true);
 assert.equal((await call('recipes',{session:current})).items.length,0);
 await call('stop',{session:current});
 const unknown=await dropping;assert.equal(unknown.status,'UNKNOWN');assert.equal(unknown.steps.length,1);
 assert.deepEqual(b.ledger(),['SKU:8','Alpha:True','Finish','Beta:True','Drop']);
 assert.ok(!fs.readFileSync(path.join(root,'records.jsonl'),'utf8').includes(text));
 console.log("PASS: preview, text, toggle, restart, fresh references, recipe parameters, interruptible MCP, local pause, stop, independent ledger");
}
const watchdog=setTimeout(()=>{app?.kill();rpc.kill();process.exit(2)},58000);
main().catch(e=>{console.error(e);process.exitCode=1}).finally(()=>{clearTimeout(watchdog);rpc.stdin.end();app?.kill();rpc.kill()});
