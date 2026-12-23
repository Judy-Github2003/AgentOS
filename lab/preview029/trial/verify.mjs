import {readFileSync,existsSync,statSync} from 'node:fs';
import {join} from 'node:path';
import assert from 'node:assert/strict';
import {root,sha,runChild} from './instance.mjs';
import {challenge} from './challenge.mjs';
import {verifyPairs,negativeControls} from './pairs.mjs';
const read=f=>readFileSync(join(root,f),'utf8'),json=f=>JSON.parse(read(f));
const hash=f=>sha(readFileSync(join(root,f)));
const all=new Set();
if(existsSync(join(root,'SHA256SUMS'))){
 for(const r of read('SHA256SUMS').trim().split(/\r?\n/)){
   const m=r.match(/^([a-f0-9]{64})  (.+)$/);assert(m);
   assert(!m[2].includes('..')&&!all.has(m[2]));
   assert.equal(hash(m[2]),m[1],m[2]);all.add(m[2]);
 }
 for(const f of ['bin/agentos-action-mcp.exe','bin/agentos-discover.exe','src/gateway.rs','src/discovery.rs','verify.mjs','audit.mjs','pairs.mjs','instance.mjs','run.mjs','challenge.mjs'])assert(all.has(f));
}
const runId=process.argv[2];assert.match(runId??'',/^[a-f0-9]{32}$/);const freeze=json('evidence/'+runId+'/freeze.json');
assert.equal(hash('src/discover.rs'),freeze.wrapper.toLowerCase());
assert.equal(hash('src/discovery.rs'),freeze.source.toLowerCase());
assert.equal(hash('bin/agentos-discover.exe'),freeze.discover.toLowerCase());

function inspect(id,strict){
 const p='evidence/'+id+'/',file=f=>json(p+f+'.json'),lines=f=>read(p+f+'.jsonl').trim().split(/\r?\n/).map(l=>JSON.parse(l));
 const info=file('instance'),stopped=file('stopped'),summary=file('results'),inputs=file('inputs'),selection=file('choice');
 assert.equal(id,info.id);assert.equal(info.sha256,freeze.gitea.toLowerCase());
 assert.equal(info.host,'127.0.0.1');assert(stopped.exited&&stopped.pid===info.process);
 assert.equal(inputs.source,freeze.source.toLowerCase());assert.equal(inputs.discover,freeze.discover.toLowerCase());
 assert.equal(inputs.input,hash(p+'swagger.json'));assert.equal(selection.specSha256,inputs.input);
 assert.equal(inputs.intent,freeze.intent);assert.equal(selection.operationId,summary.discovered);
 assert.equal(selection.candidates.length,1);
 assert.equal(inputs.paths,308);assert.equal(inputs.operations,482);
 assert(Date.parse(inputs.utc)>Date.parse(freeze.utc));
 const ch=challenge(join(root,p));assert.equal(ch.passed,7);
 if(strict){
  assert.equal(hash('bin/agentos-action-mcp.exe'),summary.gatewaySha256);
  assert(summary.mandatoryPreview);assert.equal(summary.gatewayVersion,'0.1.1');
 }
 const before=file('before'),baseline=file('baseline'),final=file('final'),events=lines('events'),states=lines('states'),
 grants=file('grants'),arr=lines('arrivals'),faults=lines('faults'),reserved=file('reservations');
 assert.deepEqual(grants['write:issue'].repoPermissions,grants['read:issue'].repoPermissions);
 assert.deepEqual(before.issues,[]);assert.equal(final.issues.length,3);assert.equal(new Set(final.issues.map(x=>x.title)).size,1);
 assert.equal(final.repoId,file('repository').id);assert.equal(final.repo,info.repo);assert.equal(final.owner,info.owner);
 for(const [key,n] of [['baseline',1],['after-preflight',1],['after-denial',1],['after-success',2],['after-recovery',3]]){
  assert.deepEqual(file(key),{...final,issues:final.issues.slice(0,n)});
 }
 const pairs=verifyPairs(events,final);
 assert.deepEqual(pairs,{ok:true,count:4,created:3,forbidden:1,undelivered:1});
 assert.deepEqual(pairs,summary.upstream);
 const neg=negativeControls(events,final);assert.deepEqual(neg,file('controls'));assert.equal(neg.rejected,20);
 const pending=new Map(),seen=new Set(),calls=[],tools=file('tools');
 for(const line of lines('mcp')){
   const {session,role,direction,packet}=line,key=session+'/'+packet.id;
   assert.equal(packet.jsonrpc,'2.0');
   if(packet.id===undefined){assert.equal(packet.method,'notifications/initialized');continue}
   if(direction==='toServer'){
      assert(!seen.has(key));seen.add(key);pending.set(key,line);continue;
   }
   assert.equal(direction,'fromServer');const rq=pending.get(key);assert(rq&&rq.role===role);pending.delete(key);assert(!packet.error);
   if(rq.packet.method==='initialize'){assert.equal(packet.result.serverInfo.version,strict?'0.1.1':'0.1.0');continue}
   if(rq.packet.method==='tools/list'){assert.deepEqual(packet.result.tools,tools);continue}
   assert.equal(rq.packet.method,'tools/call');
   const {name,arguments:args}=rq.packet.params;
   const s=states[calls.length];
   assert.equal(s.session,session);assert.equal(s.role,role);assert.equal(s.operation,args.operation);
   assert.equal(s.tool,name);assert.deepEqual(s.result,packet.result.structuredContent);
   assert.deepEqual(s.result,JSON.parse(packet.result.content[0].text));
   calls.push({...s,args});
 }
 assert.equal(pending.size,0);assert.equal(calls.length,strict?22:17);assert.equal(calls.length,states.length);
 const map=Object.fromEntries(calls.map(c=>[c.label,c]));assert.equal(Object.keys(map).length,calls.length);
 const expected={plan:'READY','missing-title':'INVALID','unexpected-field':'INVALID','no-write-scope':'DENIED_PREFLIGHT','server-refusal':'DENIED_SERVER',write:'RECEIVED',verified:'VERIFIED','same-call':'DUPLICATE_BLOCKED','changed-payload':'CONFLICT','plan-lost':'READY','lost-receipt':'UNKNOWN','blocked-replay':'DUPLICATE_BLOCKED',recovered:'VERIFIED','not-forwarded':'UNKNOWN','no-row':'UNKNOWN','no-retry':'DUPLICATE_BLOCKED','no-reservation':'UNKNOWN'};
 if(strict)Object.assign(expected,{'no-preview':'PREVIEW_REQUIRED','modified-title':'PREVIEW_REQUIRED','other-session':'PREVIEW_REQUIRED','plan-denied':'READY','plan-absent':'READY'});
 for(const [k,v] of Object.entries(expected))assert.equal(map[k].result.status,v,k);
 assert.equal(arr.length,5);assert.equal(reserved.length,4);assert.equal(faults.length,2);
 assert.equal(new Set(arr.map(x=>x.op)).size,5);assert.equal(new Set(arr.map(x=>x.request)).size,5);
 assert.equal(arr[0].body,baseline.issues[0].body);
 for(const [i,x] of arr.entries()){
   assert.equal(x.body,'op='+x.op+' request='+x.request);
   assert.equal(x.mode,i===1?'read':'write');assert.equal(x.method,'POST');
   assert.equal(x.path,'/api/v1/repos/'+info.owner+'/'+info.repo+'/issues');
   const {mode,...fields}=x;
   const group=events.filter(e=>e.op===x.op);
   if(i===4)assert.equal(group.length,0);else{assert.equal(group.length,2);assert.deepEqual(group[0],{...fields,kind:'send'})}
   if(i===0)continue;
   const reservation=reserved.filter(r=>r.operation===x.op);
   assert.deepEqual(reservation,[{operation:x.op,request:x.request,title:x.title,repo:info.repo}]);
   const c=map[['','server-refusal','write','lost-receipt','not-forwarded'][i]];
   assert.equal(c.result.operation,x.op);assert.equal(c.result.request,x.request);
   assert.equal(c.args.title,x.title);assert.equal(c.result.autoRetry,false);assert.equal(c.tool,selection.operationId);
   if(strict){
     const plan=map[['','plan-denied','plan','plan-lost','plan-absent'][i]];
     assert(calls.indexOf(plan)<calls.indexOf(c));assert.equal(plan.session,c.session);
     assert.deepEqual({...plan.args,previewId:plan.result.previewId},c.args);
     assert.match(c.args.previewId,/^[0-9a-f]{64}$/);assert.equal(plan.result.plan.repo,info.repo);
     assert.equal(plan.result.plan.source,inputs.input);
   }
 }
 if(strict){
   const denied=file('permission-denied');assert.equal(denied.request,arr[1].request);assert.equal(denied.op,arr[1].op);
   assert.equal(denied.status,403);assert.match(denied.reason,/write:issue/);
   assert.equal(map['other-session'].args.previewId,map.plan.result.previewId);assert.notEqual(map['other-session'].session,map.plan.session);
   assert.notEqual(map['modified-title'].args.title,map.plan.args.title);
 }
 for(const [i,f] of faults.entries()){
   assert.equal(f.op,arr[3+i].op);assert.equal(f.request,arr[3+i].request);
   assert.equal(f.forwarded,i===0);assert.equal(f.kind,i?'drop_before_upstream':'drop_after_upstream');
 }
 assert.equal(map['server-refusal'].result.http,403);assert.equal(map.write.result.http,201);
 assert.equal(map.write.result.id,map.verified.result.id);
 assert.equal(map.write.result.number,map.verified.result.number);
 assert.equal(map['no-row'].operation,arr[4].op);assert.equal(map['no-row'].result.reason,'NO_UNIQUE_ROW');
 assert.notEqual(map.recovered.session,map['lost-receipt'].session);
 for(const [k,n] of [['verified',2],['recovered',3]]){
    const v=map[k].result,row=final.issues[n-1];
    assert.equal(v.id,row.id);assert.equal(v.number,row.index);assert.equal(v.title,row.title);
    assert.equal(v.operation,arr[n].op);assert.equal(v.request,arr[n].request);assert.equal(v.source,'sqlite-read-only');
 }
 for(const [k,n] of [['same-call',2],['changed-payload',2],['blocked-replay',3],['no-retry',4]])assert.equal(map[k].operation,arr[n].op);
 for(const stage of Object.values(summary.stages))assert(Object.values(stage).every(n=>n===0));
 let dbRechecked=false;
 if(process.argv.includes('--local-db')){
   const fresh=JSON.parse(runChild(process.execPath,['--no-warnings',join(root,'audit.mjs'),join(root,'runtime',id,'data','trial.db'),info.owner,info.repo]));
   assert.deepEqual(final,fresh);dbRechecked=true;
 }
 return {id,strict,dbRechecked,blindChecks:ch.passed,calls:calls.length,upstream:pairs,controls:neg.rejected,unknownRetained:1};
}
const id=runId;
assert.match(id??'',/^[a-f0-9]{32}$/, 'Supply the local synthetic trial run ID');
console.log(JSON.stringify({ok:true,mode:'local-trial-replay',run:inspect(id,true)},null,2));
