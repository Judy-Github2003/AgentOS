import {createServer} from 'node:http';
import {randomBytes,randomUUID} from 'node:crypto';
import {spawn} from 'node:child_process';
import {readFileSync,readdirSync} from 'node:fs';
import {join} from 'node:path';
import {once} from 'node:events';
import {createInterface} from 'node:readline';
import assert from 'node:assert/strict';
import {isolated,root,sha} from './instance.mjs';
import {verifyPairs,negativeControls} from './pairs.mjs';

const uid=()=>randomUUID().replaceAll('-','');
const address='127.0.0.1';
const cp=join(root,'bin','agentos-action-mcp.exe');
const credential=()=>randomBytes(32).toString('hex');

async function test(ctx){
 const {api,owner,repo,choice,writer,reader,mark,log,write,audit,before,env,id,runtime,info}=ctx;
 const allowed='/api/v1/repos/'+owner+'/'+repo+'/issues';
 assert.equal(ctx.meta.basePath+choice.path.replace('{owner}',owner).replace('{repo}',repo),allowed);
 assert.equal(choice.method,'POST');
 mark('check constraints');
 const grants={};
 for(const [mode,key] of [['write:issue',writer],['read:issue',reader]]){
   const resp=await api('/api/v1/repos/'+owner+'/'+repo,key);
   assert.equal(resp.status,200);assert.equal(resp.val.id,info.id);
   assert.ok(resp.val.private&&!resp.val.archived&&resp.val.has_issues);
   grants[mode]={repoPermissions:resp.val.permissions,repoId:resp.val.id,repositoryReadable:true};
 }
 write('grants.json',grants);
 const modes=new Map(),events=[],faults=[],states=[],processes=[],errors=[],dropped=new Set(),notForwarded=new Set(),arrivals=[];
 const track=(row)=>{events.push(row);log('events.jsonl',row)};
 const relay=createServer(async (req,res)=>{
   try{
    const mode=modes.get(req.headers.authorization);
    if(!mode ||req.url!==allowed||req.method!=='POST'||req.socket.remoteAddress!==address){res.writeHead(403);return res.end()}
    const op=req.headers['x-operation-id'],request=req.headers['x-request-id'];
    assert.match(op,/^[a-f0-9]{32}$/);assert.match(request,/^[a-f0-9]{32}$/);
    let data='';req.setEncoding('utf8');for await(const chunk of req){data+=chunk;assert(data.length<2000)}
    const {title,body}=JSON.parse(data);assert.deepEqual(JSON.parse(data),{title,body});
    assert.equal(body,'op='+op+' request='+request);
    assert.match(title,/^[\p{L}\p{N} _-]{1,90}$/u);
    const common={op,request,method:req.method,path:req.url,title,body};
    log('arrivals.jsonl',{...common,mode});arrivals.push(common);
    if(notForwarded.has(op)){
       const f={op,request,kind:'drop_before_upstream',forwarded:false};
       faults.push(f);log('faults.jsonl',f);return res.destroy();
    }
    track({...common,kind:'send'});
    const answer=await api(req.url,mode==='read'?reader:writer,{title,body});
    const {status,val}=answer;
    if(status===403)write('permission-denied.json',{status,op,request,mode,reason:String(val.message).replace(/[a-f0-9]{32,}/gi,'[redacted]').slice(0,230)});
    const receipt=status===201?{id:val.id,number:val.number,title:val.title,body:val.body,poster:val.user.login,state:val.state}:null;
    const delivered=!dropped.has(op);
    track({...common,kind:'response',status,receipt,delivered});
    if(status!==201 && status!==403)console.warn('Unexpected Gitea status',status);
    if(!delivered){
      const f={op,request,kind:'drop_after_upstream',forwarded:true,status};
      faults.push(f);log('faults.jsonl',f);return res.destroy();
    }
    res.writeHead(status,{'Content-Type':'application/json'});res.end(answer.txt);
   }catch(e){errors.push(e);res.destroy()}
 });
 relay.listen(0,address);await once(relay,'listening');
 const port=relay.address().port;
 let n=0;
 async function start(role='writer'){
   const grant=credential(),session=++n;
   const auth='Bearer '+grant;
   modes.set(auth,role==='writer'?'write':'read');
   const child=spawn(cp,[],{cwd:root,env:{...env,LAB_RUN:id,LAB_PORT:String(port),LAB_GRANT:grant,LAB_SCOPE:role==='reader'?'read:issue':'write:issue'},
     windowsHide:true,stdio:['pipe','pipe','pipe']});
   const exit=once(child,'exit');
   let errmsg='';child.stderr.on('data',c=>{errmsg+=String(c).slice(0,120)});
   const pending=new Map();
   const stop=async()=>{modes.delete(auth);child.stdin.end();const timeout=setTimeout(()=>child.kill(),4500);const [code]=await exit;clearTimeout(timeout);assert.equal(code,0)};
   processes.push({stop,child});
   exit.then(()=>{for(const f of pending.values())f.reject(new Error('MCP stopped: '+errmsg.slice(0,140)))});
   const lines=createInterface({input:child.stdout});
   const send=obj=>{
     const packet={jsonrpc:'2.0',...obj};
     log('mcp.jsonl',{session,role,direction:'toServer',packet});
     child.stdin.write(JSON.stringify(packet)+'\n');
   };
   lines.on('line',line=>{
     const packet=JSON.parse(line);
     log('mcp.jsonl',{session,role,direction:'fromServer',packet});
     const resolve=pending.get(packet.id);if(resolve)resolve.resolve(packet);
   });
   let ix=0;
   const request=async(method,params)=>{
     const counter=++ix, gate=Promise.withResolvers();
     pending.set(counter,gate);
     const timer=setTimeout(()=>gate.reject(new Error('MCP timeout')),20000);
     try{send({id:counter,method,params});const r=await gate.promise;assert.equal(r.error,undefined);return r.result}
     finally{pending.delete(counter);clearTimeout(timer)}
   };
   await request('initialize',{protocolVersion:'2025-11-25',clientInfo:{name:'agentos-trial',version:'1'},capabilities:{}});
   send({method:'notifications/initialized'});
   const {tools}=await request('tools/list',{});
   assert.deepEqual(tools.map(t=>t.name),['preview',choice.operationId,'check_receipt']);
   if(session===1)write('tools.json',tools);
   const call=async(label,tool,args,expected)=>{
     const r=await request('tools/call',{name:tool,arguments:args});
     const result=r.structuredContent;
     const line={label,role,session,tool,operation:args.operation,result};
     log('states.jsonl',line);states.push(line);
     assert.equal(result?.status,expected,label+' yielded '+result?.status);
     return result;
   };
   return {call,stop};
 }
 const title='核对物料清单 17';
 const act=choice.operationId;
 const args=()=>({operation:uid(),title});
 const snapshot=(file,total)=>{const d=audit();write(file+'.json',d);assert.equal(d.issues.length,total);return d};
 try{
   mark('known route control');
   const baseline=credential();modes.set('Bearer '+baseline,'write');
   const op=uid(),request=uid();
   const r=await fetch('http://'+address+':'+port+allowed,{method:'POST',redirect:'error',signal:AbortSignal.timeout(12000),
       headers:{Authorization:'Bearer '+baseline,'Content-Type':'application/json','x-operation-id':op,'x-request-id':request},
       body:JSON.stringify({title,body:'op='+op+' request='+request})});
   modes.delete('Bearer '+baseline);assert.equal(r.status,201,'baseline HTTP '+r.status);
   const b=await r.json();const first=snapshot('baseline',1);
   assert.equal(first.issues[0].id,b.id);assert.equal(b.number,1);
   mark('MCP plan and invalid inputs');
   const m=await start(), valid=args(),lost=args(),absent=args(),readonly=args(),forbidden=args();
   const preview=await m.call('plan','preview',valid,'READY');
   assert.equal(preview.sent,false);assert.equal(preview.plan.repositoryId,before.repoId);
   await m.call('no-preview',act,args(),'PREVIEW_REQUIRED');
   await m.call('modified-title',act,{...valid,title:'中途更换',previewId:preview.previewId},'PREVIEW_REQUIRED');
   valid.previewId=preview.previewId;
   await m.call('missing-title',act,{operation:uid()},'INVALID');
   await m.call('unexpected-field',act,{...args(),assignees:['other']},'INVALID');
   const read=await start('reader');
   await read.call('no-write-scope',act,readonly,'DENIED_PREFLIGHT');
   await read.stop();
   assert.equal(arrivals.length,1);
   assert.deepEqual(snapshot('after-preflight',1),first);
   mark('Gitea permission check with stale scope');
   const stale=await start('stale');
   await stale.call('other-session',act,valid,'PREVIEW_REQUIRED');
   forbidden.previewId=(await stale.call('plan-denied','preview',forbidden,'READY')).previewId;
   await stale.call('server-refusal',act,forbidden,'DENIED_SERVER');
   await stale.stop();
   assert.equal(events.at(-1).status,403);assert.deepEqual(snapshot('after-denial',1),first);
   mark('positive dispatch and audit');
   const ok=await m.call('write',act,valid,'RECEIVED');
   const check=await m.call('verified','check_receipt',{operation:valid.operation},'VERIFIED');
   assert.equal(check.id,ok.id);assert.equal(check.number,ok.number);assert.equal(check.request,ok.request);
   snapshot('after-success',2);
   await m.call('same-call',act,valid,'DUPLICATE_BLOCKED');
   await m.call('changed-payload',act,{...valid,title:'不同内容'},'CONFLICT');
   mark('lost response after commit');
   dropped.add(lost.operation);
   lost.previewId=(await m.call('plan-lost','preview',lost,'READY')).previewId;
   const u=await m.call('lost-receipt',act,lost,'UNKNOWN');
   assert.equal(u.autoRetry,false);assert.equal(events.at(-1).status,201);
   await m.stop();
   mark('fresh MCP process and readback');
   const m2=await start();
   await m2.call('blocked-replay',act,lost,'DUPLICATE_BLOCKED');
   const back=await m2.call('recovered','check_receipt',{operation:lost.operation},'VERIFIED');
   assert.equal(back.request,u.request);assert.equal(back.number,3);
   snapshot('after-recovery',3);
   mark('no upstream evidence');
   notForwarded.add(absent.operation);
   absent.previewId=(await m2.call('plan-absent','preview',absent,'READY')).previewId;
   await m2.call('not-forwarded',act,absent,'UNKNOWN');
   await m2.call('no-row','check_receipt',{operation:absent.operation},'UNKNOWN');
   await m2.call('no-retry',act,absent,'DUPLICATE_BLOCKED');
   await m2.call('no-reservation','check_receipt',{operation:uid()},'UNKNOWN');
   await m2.stop();
   mark('independent pairing controls');
   const final=snapshot('final',3);
   assert.equal(arrivals.length,5);assert.equal(new Set(arrivals.map(r=>r.op)).size,5);
   assert.equal(faults.length,2);assert.equal(errors.length,0);
   const pairs=verifyPairs(events,final);const negatives=negativeControls(events,final);
   write('controls.json',negatives);
   assert.equal(negatives.total,negatives.rejected);
   const ledger=readdirSync(join(runtime,'operations')).map(f=>JSON.parse(readFileSync(join(runtime,'operations',f),'utf8')));
   assert.equal(ledger.length,4);write('reservations.json',ledger);
   const counts={screenshots:0,ocr:0,coordinateClicks:0,simulatedInput:0,semanticControls:0,humanBusinessActions:0};
   const summary={passed:true,run:id,discovered:act,gatewaySha256:sha(readFileSync(cp)),gatewayVersion:'0.1.1',mandatoryPreview:true,repository:owner+'/'+repo,
      sessions:n,stages:{discovery:counts,execution:counts,verification:counts},
      countersBasis:'Code paths and transport trace in this isolated lab, no system-wide UI monitoring',
      mcpCalls:states.length,arrivals:arrivals.length,upstream:pairs,unknownFaults:faults.length,ledger:ledger.length,baselineRows:1,
      mcpRows:2,finalRows:final.issues.length,negativeTests:negatives.total,negativeRefused:negatives.rejected,
      autoWriteRetries:0,recovered:back.number,unresolved:1};
   write('results.json',summary);
   console.log(JSON.stringify(summary));
 }finally{
   for(const {child,stop} of processes)if(child.exitCode==null&&child.signalCode==null)await stop().catch(()=>{});
   relay.closeAllConnections();relay.close();
 }
}
await isolated(test);
