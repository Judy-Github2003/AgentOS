// Run after freezing the generic binary. Inputs from an isolated synthetic instance.
import {connect,hash} from './business-rpc.mjs';
import fs from 'node:fs';
import {execFileSync} from 'node:child_process';
import path from 'node:path';
import assert from 'node:assert/strict';
const [exe,source,dir]=process.argv.slice(2);
const read=k=>fs.readFileSync(path.join(source,k),'utf8').trim();
const dest=k=>path.join(dir,k);
const run=(...args)=>execFileSync(exe,args,{encoding:'utf8',windowsHide:true});
fs.mkdirSync(dir);
const spec=path.join(source,'spec.json');
const cat=JSON.parse(run('catalog','--spec',spec));
const find=(description,method)=>{
 const hits=cat.operations.filter(x=>x.summary===description&&x.method===method&&!x.deprecated);assert.equal(hits.length,1);return hits[0].id;
};
const fields=['body_appid','body_title','body_message','body_priority'];
const select=[{id:find('Create a message.','POST'),name:'message.create',description:'向指定合成应用发布一条站内消息',fields,required:fields},
{id:find('Return all messages from a specific application.','GET'),name:'message.list',description:'读取指定应用的消息',fields:['query_limit']}];
fs.writeFileSync(dest('selection.json'),JSON.stringify(select,null,2));
const pack=dest('holdout.pack.json');
const result=JSON.parse(run('build','--spec',spec,'--select',dest('selection.json'),'--origin',read('origin.txt'),'--out',pack));
const token=read('token.txt');
assert(token.length>8);
const open=()=>connect(exe,pack,dest('journal'),token,(req,res)=>{
 const log=JSON.stringify({req,res});assert(!log.includes(token));fs.appendFileSync(dest('mcp.jsonl'),log+'\n');
});
let rpc=await open();
const args={body_appid:1,body_title:'入库复核',body_message:'模拟批次 HV46-271 已复核',body_priority:3,_operation:'HV46-271'};
const list=async()=>{const x=await rpc.call('message.list',{path_id:1,query_limit:10});assert.equal(x.status,'ACK');return x.data.messages||[]};
try{
 assert.equal((await list()).length,0);
 const p=await rpc.call('message.create',args);assert.equal(p.status,'PREVIEW');assert.equal(p.sent,false);
 const ack=await rpc.call('message.create',{...args,_execute:true});
 console.log('first dispatch',ack.status,ack.http);
 assert.equal(ack.status,'ACK');assert.equal(ack.fingerprint,p.fingerprint);
 await rpc.close();rpc=await open();
 const dup=await rpc.call('message.create',{...args,_execute:true});assert.equal(dup.duplicate,true);assert.equal(dup.sent,false);
 const rows=await list();assert.equal(rows.length,1);
 const row=rows[0];for(const k of ['title','message','priority','appid'])assert.equal(row[k],args['body_'+k]);
 const summary={goal:read('goal.txt'),source:cat.title,operations:cat.operations.length,sha256:hash(fs.readFileSync(exe)),result,status:'MCP_VERIFIED',writes:1,duplicateAfterRestart:dup,readback:row};
 fs.writeFileSync(dest('summary.json'),JSON.stringify(summary,null,2));console.log(summary.status,row.id);
}finally{await rpc.close()}
