// Isolated, provisioned Vikunja only. Never use data from a personal session.
import {connect,hash} from './business-rpc.mjs';
import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
const [exe,pack,accounts,dir]=process.argv.slice(2);
const cfg=JSON.parse(fs.readFileSync(pack)),users=JSON.parse(fs.readFileSync(accounts));
assert.equal(cfg.origin,'http://127.0.0.1:18463');
fs.mkdirSync(dir);
const run=path.basename(dir),write=(f,v)=>fs.writeFileSync(path.join(dir,f),JSON.stringify(v,null,2));
const log=(req,res)=>fs.appendFileSync(path.join(dir,'mcp.jsonl'),JSON.stringify({req,res})+'\n');
const open=async idx=>{
 const r=await fetch(cfg.origin+'/api/v1/login',{method:'POST',redirect:'error',headers:{'content-type':'application/json'},body:JSON.stringify(users[idx])});
 assert.equal(r.status,200);
 const {token}=await r.json();assert.equal(typeof token,'string');
 return connect(exe,pack,path.join(dir,'journal'),token,log);
};
const summary={run,pack:hash(fs.readFileSync(pack)),tasks:[],checks:[]};
const trace=(k,v)=>{summary[k]=v;write('results.json',summary)};
let rpc=await open(0);
async function call(name,args,expect='ACK'){
 const result=await rpc.call(name,args);console.log(name,result.status,result.http??'',result.data?.id??'',result.data?.code??'',result.error??'');
 if(result.status!==expect)throw Error(name+' wanted '+expect);
 return result;
}
async function submit(name,args,id){
 const a={...args,_operation:run+'-'+id};
 const p=await call(name,a,'PREVIEW');assert.equal(p.sent,false);
 const w=await call(name,{...a,_execute:true});
 assert.equal(w.fingerprint,p.fingerprint);assert.equal(w.retries,0);
 return w.data;
}
try{
 assert.equal(rpc.tools.length,8);
 const title='深圳项目交付 · '+run;
 assert.equal((await call('project.list',{query_s:title})).data.length,0);
 const proj=await submit('project.create',{body_title:title},'project');trace('project',{id:proj.id,title});
 const dup=await call('project.create',{body_title:title,_operation:run+'-project',_execute:true});
 assert.equal(dup.duplicate,true);assert.equal(dup.sent,false);
 const conflict=await call('project.create',{body_title:'不同项目',_operation:run+'-project',_execute:true},'CONFLICT');assert.equal(conflict.sent,false);
 trace('checks',['preview','duplicate','conflict']);
 const share=await submit('project.share',{path_id:proj.id,body_username:'zhangsan'},'share');
 assert.equal(share.permission,0);
 const members=(await call('project.members',{path_id:proj.id})).data;
 const hits=members.filter(x=>x.username==='zhangsan');assert.equal(hits.length,1);
 const user=hits[0];trace('member',{id:user.id,username:user.username,permission:user.permission});
 for(const [i,name] of ['需求确认','环境部署','客户验收'].entries()){
    const due='2027-01-0'+(i+4)+'T10:00:00Z';
    const task=await submit('task.create',{path_id:proj.id,body_title:name,body_due_date:due},'t'+i);
    assert.equal(task.project_id,proj.id);assert.equal(task.title,name);assert.equal(Date.parse(task.due_date),Date.parse(due));
    summary.tasks.push({id:task.id,name,due});trace('tasks',summary.tasks);
 }
 const tid=summary.tasks[1].id;
 await submit('task.assign',{path_taskID:tid,body_user_id:user.id},'assign');
 await rpc.close();rpc=await open(0);
 const check=(await call('task.assignees',{path_taskID:tid})).data;
 assert.deepEqual(check.map(a=>a.id),[user.id]);
 const pending=(await call('task.list',{query_filter:'done = false',query_per_page:50})).data.filter(x=>x.project_id===proj.id);
 assert.deepEqual(pending.map(x=>x.id).sort(),summary.tasks.map(x=>x.id).sort());
 trace('pending',pending.map(x=>x.title));trace('reopened',true);
 for(const idx of [1,2]){
   await rpc.close();rpc=await open(idx);
   const r=await call('task.create',{path_id:proj.id,body_title:'不可落账',body_due_date:summary.tasks[0].due,_operation:run+'-reject-'+idx,_execute:true},'REJECTED');
   assert([403,404].includes(r.http));trace('rejected'+idx,r.http);
 }
 trace('result','MCP_VERIFIED');
}finally{await rpc.close()}
