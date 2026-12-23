// Run only on the noninteractive desktop created by Isolated.cs.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const {spawn}=require('node:child_process'),{createInterface}=require('node:readline');
const [exe,fixture,root]=process.argv.slice(2).map(p=>path.resolve(p));
assert.match(process.env.AGENTOS_TEST_DESKTOP||'',/^AgentOS-Test-[a-f0-9]{32}$/);
fs.mkdirSync(root);
const env={...process.env,LOCALAPPDATA:root,AOS_FIXTURE_DELAY:'1'};
const opts={env,cwd:root,windowsHide:true};
const log=(name,data)=>fs.appendFileSync(path.join(root,'records.jsonl'),JSON.stringify({name,data})+'\n');
const wait=ms=>new Promise(r=>setTimeout(r,ms));
const until=async(fn,ms=8000)=>{const t=Date.now();while(Date.now()-t<ms){if(await fn())return;await wait(40)}throw Error('timeout')};
const agents=[];
function client(flag='--desktop-agent-mcp'){
 const p=spawn(exe,[flag],opts), pending=new Map();agents.push(p);let serial=0;
 createInterface({input:p.stdout}).on('line',line=>{const msg=JSON.parse(line);pending.get(msg.id)?.(msg);pending.delete(msg.id)});
 function rpc(method,params){
   const id=++serial;
   return new Promise((resolve,reject)=>{
    const t=setTimeout(()=>reject(Error('timeout '+method+' '+params.name)),46000);
    pending.set(id,msg=>{clearTimeout(t);resolve(msg)});
    p.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n')
   })
 }
 async function call(name,args={},expected){
   const res=await rpc('tools/call',{name:'desktop_'+name,arguments:args});
   assert(res.result,JSON.stringify(res.error)); const r=res.result, data=r.structuredContent;
   if(expected){assert.equal(r.isError,true,JSON.stringify(data));assert.equal(r.content[0].text,expected);log(name,expected);return;}
   if(name==='capture'){
     assert.equal(r.isError,false,r.content[0].text);
     assert.equal(r.content[0].type,'image');assert.equal(r.content[0].mimeType,'image/png');
     const bytes=Buffer.from(r.content[0].data,'base64');
     assert.equal(bytes.subarray(0,8).toString('hex'),'89504e470d0a1a0a');
     assert.equal(bytes.readUInt32BE(16),data.width);assert.equal(bytes.readUInt32BE(20),data.height);
     assert(!data.data);assert(data.width>200&&data.height>200);
   }
   assert(data,JSON.stringify(r.content[0].text));log(name,data);return data;
 }
 return {rpc,call,close:()=>p.stdin.end(),exited:()=>p.exitCode!==null,async init(n){
   const ack=await rpc('initialize',{protocolVersion:'2025-06-18',clientInfo:{name:'isolated-mcp',version:'1'},capabilities:{}});
   assert.equal(ack.result.serverInfo.version,'0.3.7');
   p.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n');
   const list=(await rpc('tools/list',{})).result.tools;
   assert.equal(list.length,n);assert.equal(new Set(list.map(x=>x.name)).size,n);
   for(const t of list){for(const field of t.inputSchema.required) assert(t.inputSchema.properties[field]);}
   log('schema',list.map(x=>x.name));
 }}
}
let app;
async function main(){
 const a=client(),b=client(),old=client('--desktop-mcp'),{call}=a;
 await Promise.all([a.init(23),b.init(23),old.init(11)]);
 assert.equal((await old.rpc('tools/call',{name:'desktop_windows',arguments:{}})).error.code,-32602);
 const launch=async(n)=>{
  const cwd=path.join(root,'case'+n);fs.mkdirSync(cwd);
  app=spawn(fixture,[],{...opts,cwd,stdio:'ignore'});
  await until(()=>fs.existsSync(path.join(cwd,'hwnd.txt')));
  const hwnd=Number(fs.readFileSync(path.join(cwd,'hwnd.txt'),'ascii'));
  const ledger=()=>fs.readFileSync(path.join(cwd,'ledger.txt'),'utf8').trim().split(/\r?\n/).filter(Boolean);
  const wins=await call('windows',{app:'Fixture',query:'隔离验证'});
  assert.equal(wins.windows.length,1);
  const {id,key}=wins.windows[0];assert.equal(id,hwnd);
  await b.call('connect',{id,key,allowActions:true},'window_changed');
  assert.equal((await b.call('status')).bound,false);
  const {session}=await call('connect',{id,key,allowActions:true});
  assert.equal((await old.call('status')).bound,false);
  const view=await call('inspect',{session});assert(!view.truncated);
  const get=label=>view.controls.find(c=>c.label===label).ref;
  return {get,session,ledger};
 }
 const first=await launch(1);
 const {session,get,ledger}=first;
 assert.equal((await call('find',{session,query:'Twin',exact:true})).count,2);
 assert.equal((await call('find',{session,query:'SKU'})).count,1);
 await call('capture',{session});
 await call('click',{session,ref:get('Twin'),operation:'false-twin',expect:'Receipt'},'ambiguous');
 const text='ITEM-A-037';
 const steps=[{ref:get('SKU @ Token'),text},{ref:get('Alpha'),desired:true}];
 const preview=await call('preview',{session,steps});assert(preview.ready);assert(!JSON.stringify(preview).includes(text));
 const job={steps,session,operation:'group-037'};
 await call('learn',{...job,name:'库存字段'},'not_verified');
 const run=await call('batch',job);assert.equal(run.status,'verified');assert.equal(run.steps.length,2);
 assert.equal((await call('batch',job)).replayed,true);
 await call('batch',{...job,steps:[steps[0]]},'operation_conflict');
 assert.deepEqual(ledger(),['SKU:10','Alpha:True']);
 const saved=await call('learn',{...job,name:'库存字段'});
 assert(saved.id&&saved.inputs===1);
 const rec=fs.readFileSync(path.join(root,'AgentOS-Studio','desktop037','recipes',saved.id+'.json'),'utf8');
 assert(!rec.includes(text));assert.equal(JSON.parse(rec).steps[0].text,'{input}');
 assert.equal((await call('verify',{session,ref:get('Alpha'),desired:true})).matched,true);
 assert.equal((await call('verify',{session,ref:get('Alpha'),desired:false})).matched,false);
 const action={session,operation:'click-finish',ref:get('Finish'),expect:'Receipt'};
 const running=call('click',action);
 await until(()=>ledger().includes('Finish'));
 const watch=await call('watch',{session,label:'Receipt',timeoutMs:4500});assert(watch.matched);
 assert.equal((await running).status,'verified');
 const repeat=await call('click',action);assert(repeat.replayed);
 assert.equal(ledger().filter(x=>x==='Finish').length,1);
 const loss={session,ref:get('Drop'),expect:'No such result',operation:'unknown-test'};
 assert.equal((await call('click',loss)).status,'UNKNOWN');
 assert((await call('click',loss)).replayed);
 assert.equal(ledger().filter(x=>x==='Drop').length,1);
 log('ledger-first',ledger());
 await call('stop',{session});app.kill();await wait(300);
 const second=await launch(2);const s=second.session;
 assert((await call('recipes',{session:s})).items.some(r=>r.id===saved.id));
 await call('resolve',{session:s,id:saved.id},'provide_values');
 const template=await call('resolve',{session:s,id:saved.id,values:['ITEM-2']});
 assert.notEqual(template.steps[0].ref,steps[0].ref);
 assert.equal((await call('batch',{session:s,steps:template.steps,operation:'reuse-037'})).status,'verified');
 assert.equal((await call('input',{session:s,operation:'next-value',ref:second.get('SKU @ Token'),text:'XYZ'})).status,'verified');
 assert.deepEqual(second.ledger(),['SKU:6','Alpha:True','SKU:3']);
 log('ledger-second',second.ledger());
 // Long asynchronous reads must not block pause, resume or retraction.
 const pausable=async(c,op)=>{
   const run=call('batch',{session:c.session,operation:op,steps:[
     {ref:c.get('Finish'),expect:'Receipt'}, {ref:c.get('Beta'),desired:true}
   ]});
   await until(()=>c.ledger().includes("Finish"));
   await call('pause',{session:c.session,operation:op});
   await until(async()=> (await call('progress',{session:c.session})).stage==='paused');
   return {run};
 };
 const job2=await pausable(second,"pause-resume-037");
 await call('resume',{session:s,operation:"pause-resume-037"});
 assert.equal((await job2.run).status,'verified');
 assert(second.ledger().includes("Beta:True"));
 await call('stop',{session:s});assert(!(await call('status')).bound);
 app.kill();await wait(220);
 const third=await launch(3);
 const watching=call("watch",{session:third.session,label:"NoSuchResult",timeoutMs:8000},"session_changed");
 const job3=await pausable(third,"pause-stop-037");
 await call("stop",{session:third.session});
 await watching;
 assert(['stopped','UNKNOWN'].includes((await job3.run).status));
 assert.deepEqual(third.ledger(),["Finish"]);
 log("stop-ledger",third.ledger());
 app.kill();await wait(220);
 const last=await launch(4);
 const job4=await pausable(last,"pause-eof-037");
 a.close();
 await until(()=>a.exited(),5000);
 assert(['stopped','UNKNOWN'].includes((await job4.run).status));
 assert.deepEqual(last.ledger(),["Finish"]);
 log("eof-ledger",last.ledger());
 console.log(JSON.stringify({pass:true,desktop:env.AGENTOS_TEST_DESKTOP,tools:23,classic:11,fixtureOnly:true,windowCapture:1,unknownReplayedWithoutWrite:true,recipeAcrossLaunch:true,parallelWatchStop:true,pauseResume:true,pausedDisconnect:true}));
}
main().catch(e=>{console.error(e);process.exitCode=1}).finally(()=>{if(app)app.kill();for(const p of agents){p.stdin.end();setTimeout(()=>p.kill(),2000).unref()}});
