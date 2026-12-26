'use strict';
// Only accepts a new synthetic CSV workload. No external archives or destinations.
const assert=require('node:assert/strict');
const fs=require('node:fs'),path=require('node:path');
const {createHash,randomBytes}=require('node:crypto');
const {spawn,execFileSync}=require('node:child_process');
const {createInterface}=require('node:readline');
const {wait,client}=require('./client.cjs');
assert.match(process.env.AGENTOS_TEST_DESKTOP||'',/^AgentOS-Test-[a-f0-9]{32}$/);
const [studio,etw,seven,work,out]=process.argv.slice(2).map(p=>path.resolve(p));
const appName='Manifest'+randomBytes(5).toString('hex');
const appPath=path.join(work,appName+'.exe');
const sfx=path.join(path.dirname(seven),'7z.sfx');
const profile=path.join(work,'profile');
const opts={env:{...process.env,LOCALAPPDATA:profile,APPDATA:profile,TEMP:profile,TMP:profile},cwd:work,windowsHide:true};
const sha=x=>createHash('sha256').update(x).digest('hex');
const read=p=>fs.readFileSync(p,'utf8');
const save=(file,value)=>fs.writeFileSync(path.join(out,file),JSON.stringify(value,null,2)+'\n',{flag:'wx'});
const append=(file,value)=>fs.appendFileSync(path.join(out,file),JSON.stringify(value)+'\n');
const capture=(file,data)=>append(file,JSON.parse(JSON.stringify(data,(k,v)=>
  ['text','key','session'].includes(k)?'[omitted]':v)));
const deadline=(p,ms)=>new Promise((resolve,reject)=>{
  const t=setTimeout(()=>reject(Error('native stage timeout')),ms);
  p.then(v=>{clearTimeout(t);resolve(v)},e=>{clearTimeout(t);reject(e)});
});
function startWitness(caseDir,ids,pid){
  const folder=path.join(caseDir,'observer');
  fs.mkdirSync(folder);
  const child=spawn(etw,[],{...opts,cwd:folder});
  const completed=new Promise(r=>child.once('close',r));
  const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]();
  const logged=[];
  let errors='';
  child.stderr.on('data',s=>errors+=s);
  async function stage(mark){
    if(mark)child.stdin.write(JSON.stringify({...ids,pid,stage:mark})+'\n');
    const expected=mark?'ACK '+mark:'READY';
    for(;;){
      const v=await deadline(lines.next(),6000);
      assert(!v.done,'ETW missing '+expected+': '+logged.join(',')+' '+errors);
      logged.push(v.value);
      if(v.value===expected)return;
    }
  }
  async function finish(){
    child.stdin.end();
    assert.equal(await deadline(completed,10000),0,errors);
    for(;;){const v=await lines.next();if(v.done)break;logged.push(v.value)}
    const events=read(path.join(folder,'events.jsonl')).trim().split(/\r?\n/).map(s=>JSON.parse(s));
    const loss=JSON.parse(read(path.join(folder,'loss.json')));
    assert.equal(loss.eventsLost,0);
    assert.equal(loss.logBuffersLost,0);
    assert(logged.some(line=>line.includes('ownRecords=0 negative=true')));
    assert.deepEqual(events.map(r=>r.event.stage),['bound','path_verified','invoke_requested','app_exited']);
    for(const v of events){
      assert.equal(v.event.pid,pid);
      assert.equal(v.pid,child.pid);
      assert.equal(v.event.operation,ids.operation);
      assert.equal(v.event.request,ids.request);
    }
    save(ids.operation+'-user-etw.json',{observer:'own in-process user ETW provider',logged,loss,events});
    // Copy the original integer FILETIME fields without JavaScript number rounding.
    fs.copyFileSync(path.join(folder,'raw.jsonl'),path.join(out,ids.operation+'-raw-etw.jsonl'),fs.constants.COPYFILE_EXCL);
    return events.length;
  }
  return {stage,finish,close:()=>child.stdin.end()};
}
function packageCsv(){
  const source=path.join(work,'incoming');
  fs.mkdirSync(source);
  const csv='dispatch,sku,quantity\r\nD-0054,SignalLamp,5\r\nD-0055,Stand,13\r\n';
  fs.writeFileSync(path.join(source,'dispatch.csv'),csv,{flag:'wx'});
  const digest=sha(csv);
  const args=['a','-t7z','-sfx'+sfx,appPath,'dispatch.csv'];
  const packLog=execFileSync(seven,args,{...opts,cwd:source,encoding:'utf8'});
  assert(packLog.includes('Everything is Ok'));
  const exeBytes=fs.readFileSync(appPath),prefix=fs.readFileSync(sfx);
  assert(exeBytes.subarray(0,prefix.length).equals(prefix));
  const provenance={studio:sha(fs.readFileSync(studio)),observer:sha(fs.readFileSync(etw)),archiver:sha(fs.readFileSync(seven)),
    sfx:sha(prefix),nativePackage:sha(exeBytes),csv:digest,descriptor:'7z.sfx + one synthetic dispatch.csv',version:packLog.trim().split('\n')[0].trim()};
  save('provenance.json',provenance);
  return {digest,provenance};
}
function controls(view){
  assert(!view.truncated && view.bound);
  const only=(action,match)=>{
    const list=view.controls.filter(c=>c.action===action&&c.enabled&&!c.ambiguous&&match.test(c.label));
    assert.equal(list.length,1,'missing or ambiguous '+action);
    return list[0].ref;
  };
  return {fill:only('fill',/^Extract to:$/),submit:only('invoke',/^Extract$/)};
}
function inspectCsv(dest){
  const outputs=fs.readdirSync(dest,{withFileTypes:true});
  assert.equal(outputs.length,1);assert(outputs[0].isFile());assert.equal(outputs[0].name,'dispatch.csv');
  const file=path.join(dest,'dispatch.csv');
  const bytes=fs.readFileSync(file);
  const digest=sha(bytes);
  const rows=bytes.toString('utf8').trim().split(/\r?\n/).map(line=>line.split(','));
  assert.deepEqual(rows[0],['dispatch','sku','quantity']);
  assert.equal(rows.length,3);
  const total=rows.slice(1).reduce((n,row)=>n+Number(row[2]),0);
  assert.equal(total,18);
  const output=execFileSync(seven,['h','-scrcSHA256','dispatch.csv'],{...opts,cwd:dest,encoding:'utf8'});
  const readback=output.match(/^SHA256 for data:\s+([0-9a-f]{64})\s*$/mi)?.[1];
  assert.equal(readback?.toLowerCase(),digest);
  return {digest,bytes:bytes.length,rows,total,secondReader:'7z h',secondDigest:readback};
}

async function run(index,manifest,prior){
  const operation='native-0'+index,request='native-r'+index;
  const ids={operation,request};
  const entity='shipment-'+index+'/dispatch.csv';
  const event=(source,kind,value)=>append('events.jsonl',{...ids,source,kind,entity,value});
  const cwd=path.join(work,'attempt'+index),destination=path.join(cwd,'shipment-'+index);
  fs.mkdirSync(cwd);
  assert.equal(sha(fs.readFileSync(appPath)),manifest.provenance.nativePackage);
  const rec=d=>capture(operation+'-mcp.jsonl',d);
  const m=client(studio,opts,rec);
  const app=spawn(appPath,[],{...opts,cwd,windowsHide:false,stdio:'ignore'});
  const exited=new Promise(resolve=>app.once('exit',resolve));
  const trace=startWitness(cwd,ids,app.pid);
  const call=m.call;
  try{
    await trace.stage();await m.init();
    let windows=[];
    for(let n=0;n<28&&!windows.length;n++){
      await wait(120);
      const list=await call('windows',{app:appName});
      assert(!list.truncated);windows=list.windows;
    }
    assert.equal(windows.length,1);
    const {id,key,app:processName,title}=windows[0];
    assert.equal(processName.toLowerCase(),(appName+'.exe').toLowerCase());
    assert.equal(title,'7-Zip self-extracting archive');
    if(!prior){
      const ro=await call('connect',{id,key,allowActions:false});
      const inspected=controls(await call('inspect',{session:ro.session}));
      await call('input',{session:ro.session,operation:'native-readonly',ref:inspected.fill,text:destination},'read_only');
      assert(!fs.existsSync(destination));
    }
    const {session}=await call('connect',{id,key,allowActions:true});
    const current=controls(await call('inspect',{session}));
    await trace.stage('bound');
    let steps=[{ref:current.fill,text:destination}];
    if(prior){
      assert.notEqual(prior.fill,current.fill);
      await call('preview',{session,steps:[{ref:prior.fill,text:destination}]},'stale_ref');
      const solved=await call('resolve',{session,id:prior.recipe,values:[destination]});
      assert(solved.preview.ready);
      assert.equal(solved.steps[0].ref,current.fill);
      assert.equal(solved.steps[0].text,destination);
      steps=solved.steps;
    }
    const job={session,operation:operation+'-destination',steps};
    const preview=await call('preview',{session,steps});
    assert(preview.ready&&preview.steps[0].action==='fill');
    const response=await call('batch',job);
    assert.equal(response.status,'verified');
    assert((await call('batch',job)).replayed);
    await call('batch',{...job,steps:[{ref:current.fill,text:destination+'-other'}]},'operation_conflict');
    const recipe=prior?.recipe || (await call('learn',{...job,name:'7-Zip delivery directory'})).id;
    const saved=JSON.parse(read(path.join(profile,'AgentOS-Studio','desktop037','recipes',recipe+'.json')));
    assert.equal(saved.steps[0].text,'{input}');
    assert(!JSON.stringify(saved).includes(destination));
    await trace.stage('path_verified');
    const submit={ref:current.submit,expect:'Close'};
    assert((await call('preview',{session,steps:[submit]})).ready);
    assert(!fs.existsSync(destination));
    event('desktop','intent',manifest.digest);
    await trace.stage('invoke_requested');
    // The dialog closes rather than exposing a stable new button. Preserve the
    // action-layer result verbatim; NEVER send another click after UNKNOWN.
    const result=await call('click',{session,...submit,operation});
    assert.equal(result.steps.length,1);
    assert(result.steps[0].dispatched&&!result.replayed);
    assert(['verified','UNKNOWN'].includes(result.status));
    event('desktop',result.status==='UNKNOWN'?'unknown':'effect',manifest.digest);
    const exitCode=await deadline(exited,8000);
    await trace.stage('app_exited');
    const etwSignals=await trace.finish();
    event('app','signal','exit-'+exitCode);
    event('etw','signal','private-observer-'+etwSignals);
    assert.equal(exitCode,0);
    const evidence=inspectCsv(destination);
    event('ledger','verify',evidence.digest);
    assert.equal(evidence.digest,manifest.digest);
    assert(!fs.existsSync(destination+'-other'));
    save(operation+'-reconcile.json',{...ids,entity,expected:manifest.digest,uiStatus:result.status,reason:result.reason,
      processExit:exitCode,submitCount:1,retryCount:0,recipeRebound:!!prior,signals:etwSignals,
      evidence,business:'file content independently matched',applicationReadback:false});
    return {fill:current.fill,recipe,status:result.status};
  }finally{
    m.close();trace.close();
    if(app.exitCode===null)app.kill();
  }
}

async function main(){
  fs.mkdirSync(profile);
  assert(!fs.existsSync(path.join(out,'events.jsonl')));
  const manifest=packageCsv();
  const a=await run(1,manifest);
  const b=await run(2,manifest,a);
  save('summary.json',{version:'0.5.4',workflow:'Native 7-Zip SFX synthetic dispatch package',sameGuiProgram:true,
    separateProcesses:true,isolatedDesktop:true,screenshots:0,ocr:0,coordinateClicks:0,
    nativeButtonInvocations:2,desktopResults:[a.status,b.status],independentFileChecks:2,
    learnedDestination:true,staleRefRejected:true,readOnlyRejected:true,operationConflictRejected:true,
    pathDuplicateReplayed:true,privateUserEtw:8,kernelEvents:0,retryCount:0,applicationReadback:false});
  console.log('PASS: receipts and independent CSV checks recorded, UI results '+a.status+' / '+b.status);
}
main().catch(e=>{console.error(e);process.exitCode=1});
