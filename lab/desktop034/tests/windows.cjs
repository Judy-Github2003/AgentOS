// Offline isolated UIA integration test. Only the synthetic process can be bound.
const fs=require('node:fs'), path=require('node:path'), {spawn,spawnSync}=require('node:child_process');
const readline=require('node:readline'), assert=require('node:assert/strict');
const [studio,fixture,dir]=process.argv.slice(2).map(x=>path.resolve(x));
fs.mkdirSync(dir);const env={...process.env,LOCALAPPDATA:path.join(dir,'profile')};fs.mkdirSync(env.LOCALAPPDATA);
const common={cwd:dir,env,windowsHide:true};
function log(name,data){fs.appendFileSync(path.join(dir,"evidence.jsonl"),JSON.stringify({name,data})+'\n');}
const pause=ms=>new Promise(r=>setTimeout(r,ms));
function worker(action,args={}) {
 const x=spawnSync(studio,['--desktop-worker'],{...common,input:JSON.stringify({action,args}),timeout:15000,encoding:'utf8'});
 assert.equal(x.status,0);return JSON.parse(x.stdout)
}
const app=spawn(fixture,[],{...common,stdio:'ignore'});
const mcp=spawn(studio,['--desktop-mcp'],common);
const reader=readline.createInterface({input:mcp.stdout})[Symbol.asyncIterator]();
let id=0;
async function rpc(method,params={}) {
 const msg={jsonrpc:'2.0',method,params,id:++id};
 mcp.stdin.write(JSON.stringify(msg)+'\n');
 const result=JSON.parse((await reader.next()).value);assert.equal(result.id,id);return result
}
async function call(name,args={},error){
 const {result}=await rpc("tools/call",{name:"desktop_"+name,arguments:args});log(name,result.structuredContent||result.content[0].text);
 if(error){assert.equal(result.isError,true);assert.equal(result.content[0].text,error);return}
 assert.ok(result.structuredContent,JSON.stringify(result.content));return result.structuredContent
}
async function test(){
 const start=Date.now();
 while(!fs.existsSync(path.join(dir,"hwnd.txt"))){await pause(120);assert.ok(Date.now()-start<5500,'fixture window missing')}
 const handle=Number(fs.readFileSync(path.join(dir,'hwnd.txt'),'ascii'));
 const target=worker('list').ok.windows.find(w=>w.id===handle);
 assert.ok(target?.app.toLowerCase()===path.basename(fixture).toLowerCase()&&target.title==='AgentOS Desktop 034 Fixture','synthetic window not listed');
 const bind=allowActions=>worker('bind',{id:target.id,key:target.key,allowActions}).ok.session;
 log("init",await rpc("initialize",{protocolVersion:"2025-06-18",clientInfo:{name:"check",version:"1"},capabilities:{}}));
 mcp.stdin.write(JSON.stringify({jsonrpc:"2.0",method:"notifications/initialized"})+'\n');
 const tools=(await rpc("tools/list")).result.tools.map(t=>t.name);log("tools",tools);assert.equal(tools.length,5);
 assert.equal((await rpc("tools/call",{name:"desktop_bind",arguments:{}})).error.code,-32602);
 assert.equal((await call("status")).bound,false);
 let session=bind(false);
 const observe=()=>call('observe',{session});
 let snapshot=await observe();
 const item=label=>snapshot.controls.find(c=>c.label===label);
 const step=(label,to)=>({ref:item(label).ref,...(typeof to==='boolean'?{desired:to}:{expect:to})});
 const run=(operation,steps,error)=>call('run',{session,operation,steps},error);
 await run('readonly-1',[step('Alpha',true)],'read_only');
 const old=session; session=bind(true);await call('observe',{session:old},'session_changed');
 snapshot=await observe();assert.equal(item('Alpha').value,false);assert.ok(item('Twin').ambiguous);
 const comparison=worker('compare',{session});log('compare',comparison);assert.ok(comparison.ok?.controls>=7,JSON.stringify(comparison));
 const delta=await call("observe",{session,since:snapshot.revision});
 assert.equal(delta.full,false);assert.deepEqual(delta.controls,[]);assert.deepEqual(delta.removed,[]);
 const guide=await call("guide",{session,ref:item('Alpha').ref});assert.equal(guide.status,"shown");
 await run("ambiguous1",[step('Twin','Never')],'ambiguous');
 const sequence=[step('Alpha',true),step('Beta',true),step('Finish','Receipt')];
 let result=await run("sequence1",sequence);assert.equal(result.status,'verified');assert.equal(result.steps.length,3);
 const changed=await call('observe',{session,since:delta.revision});
 assert.equal(changed.full,false);assert.deepEqual(changed.controls.map(c=>c.label).sort(),["Alpha","Beta","Receipt"]);
 assert.equal((await run("sequence1",sequence)).replayed,true);
 await run("sequence1",[step("Alpha",false)],'operation_conflict');
 const again=await run("nochange1",[step('Beta',true)]);assert.equal(again.steps[0].dispatched,false);
 const drop=[step('Drop','Absent')];
 assert.equal((await run("drop-test",drop)).status,"UNKNOWN");
 assert.equal((await run("drop-test",drop)).replayed,true);
 const oldAlpha=step('Alpha',false);
 assert.equal((await run("replace-1",[step('Replace','not expected')])).status,"UNKNOWN");
 snapshot=await observe();assert.notEqual(item("Alpha").ref,oldAlpha.ref);
 await run("staleref1",[oldAlpha],"stale_ref");
 const pending=run('stop-test',[step('Drop','NoReply'),step('Beta',false)]);
 const ledger=()=>fs.readFileSync(path.join(dir,'ledger.txt'),'utf8').trim().split(/\r?\n/);
 const limit=Date.now()+3500;while(ledger().filter(x=>x==='Drop').length<2 && Date.now()<limit)await pause(40);
 const stop=worker("stop",{session});log("stop",stop);assert.equal(stop.ok?.bound,false);
 const stopped=await pending;assert.equal(stopped.status,'UNKNOWN');assert.equal(stopped.steps.length,1);
 assert.equal((await call("status")).bound,false);
 assert.deepEqual(ledger(),["Alpha:True","Beta:True","Finish","Drop","Replace","Drop"]);
 log("independent-ledger",ledger());console.log('PASS: independent ledger, ordered steps, idempotency, stale, ambiguity, stop and lost acknowledgement');
}
const timeout=setTimeout(()=>{app.kill();mcp.kill();process.exit(2)},55000);
test().catch(e=>{console.error(e);process.exitCode=1}).finally(()=>{clearTimeout(timeout);mcp.stdin.end();app.kill();mcp.kill()});