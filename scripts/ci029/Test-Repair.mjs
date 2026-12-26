// Isolated compatibility proxy. Only this test process changes route shape or suppresses a response.
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import {execFileSync} from 'node:child_process';
import {once} from 'node:events';
import assert from 'node:assert/strict';
import {connect} from './business-rpc.mjs';
const [exe,spec,accounts,dir]=process.argv.slice(2);
fs.mkdirSync(dir);
const origin='http://127.0.0.1:18463',local='http://127.0.0.1:18464';
const [user]=JSON.parse(fs.readFileSync(accounts));
assert.equal(user.username,'aosowner');
const token=(await (await fetch(origin+'/api/v1/login',{method:'POST',headers:{'Content-Type':'application/json'},redirect:'error',body:JSON.stringify(user)})).json()).token;
assert(token);
const file=k=>path.join(dir,k);
function save(k,v){const p=file(k);fs.writeFileSync(p,JSON.stringify(v,null,2),{flag:'wx'});return p}
const cli=(...a)=>JSON.parse(execFileSync(exe,a,{encoding:'utf8',windowsHide:true,stdio:['ignore','pipe','pipe']}));
const trace=[];
const doc=JSON.parse(fs.readFileSync(spec));
let upgraded=false;
const server=http.createServer(async(req,res)=>{
 try{
   const u=new URL(req.url,local);const method=req.method;
   const valid=method==='GET'&&u.pathname===(upgraded?'/api/v1/project-index':'/api/v1/projects');
   const write=method==='PUT'&&u.pathname==='/api/v1/projects';
   if(!valid&&!write){trace.push({method,path:u.pathname,http:404});res.writeHead(404,{'Content-Type':'application/json'});res.end('{"reason":"changed"}');return}
   assert.equal(req.headers.authorization,'Bearer '+token);
   let data='';for await(const b of req)data+=b;
   if(write)assert.deepEqual(JSON.parse(data),{title:'回执缺失核验-046'});
   const x=await fetch(origin+'/api/v1/projects'+u.search,{method,redirect:'error',headers:{authorization:req.headers.authorization,'content-type':'application/json'},body:write?data:undefined});
   const body=await x.text();
   trace.push({method,path:u.pathname,http:x.status,suppressed:write,upstream:'/api/v1/projects'});
   if(write){res.destroy();return}
   res.writeHead(x.status,{'Content-Type':'application/json'});res.end(body);
 }catch{res.destroy()}
});
server.listen(18464,'127.0.0.1');await once(server,'listening');
const open=pack=>connect(exe,pack,file('journal'),token,(req,res)=>fs.appendFileSync(file('mcp.jsonl'),JSON.stringify({req,res})+'\n'));
let rpc;
try{
 const selection=save('selection.json',[{id:'GET /projects',name:'project.list',fields:['query_s']},{id:'PUT /projects',name:'project.create',fields:['body_title'],required:['body_title']}]);
 const old=file('old.pack.json');
 cli('build','--spec',spec,'--select',selection,'--origin',local,'--out',old);
 rpc=await open(old);
 const search={query_s:'回执缺失核验-046'};
 const pre=await rpc.call('project.list',search);
 assert.equal(pre.status,'ACK');assert.equal(pre.data.length,0);
 upgraded=true;
 const stale=await rpc.call('project.list',search);
 assert.equal(stale.http,404);await rpc.close();rpc=null;
 doc.paths['/project-index']={get:doc.paths['/projects'].get};delete doc.paths['/projects'].get;
 const repair=(suffix,document)=>{
  const x=save(suffix+'.json',document);
  try{return cli('repair','--spec',x,'--pack',old,'--out',file(suffix+'.pack.json'))}
  finally{fs.unlinkSync(x)}
 };
 const fixed=repair('new',doc);
 assert.equal(fixed.changes.length,1);assert.equal(fixed.changes[0].new,'/api/v1/project-index');
 const refusals=[];
 for(const k of ['ambiguous','method','auth','type']){
  const d=structuredClone(doc),op=d.paths['/project-index'].get;
  if(k==='ambiguous')d.paths['/second-index']={get:op};
  if(k==='method')d.paths['/project-index']={post:op};
  if(k==='auth')op.security=[];
  if(k==='type')op.parameters.find(p=>p.name==='s').type='integer';
  let rejected=false;
  try{repair(k,d)}catch(e){if(e.status!==1)throw e;refusals.push({k,reason:e.stderr.toString().trim()});rejected=true}
  assert(rejected&&!fs.existsSync(file(k+'.pack.json')));
 }
 rpc=await open(file('new.pack.json'));
 assert.equal((await rpc.call('project.list',search)).status,'ACK');
 const args={body_title:search.query_s,_operation:'ack-lost-046'};
 assert.equal((await rpc.call('project.create',args)).status,'PREVIEW');
 args._execute=true;
 const unknown=await rpc.call('project.create',args);assert.equal(unknown.status,'UNKNOWN');
 await rpc.close();rpc=await open(file('new.pack.json'));
 const repeat=await rpc.call('project.create',args);
 assert.equal(repeat.status,'UNKNOWN');assert.equal(repeat.sent,false);
 const readback=await rpc.call('project.list',search);assert.equal(readback.data.length,1);
 assert.equal(readback.data[0].title,search.query_s);
 assert.equal(trace.filter(x=>x.method==='PUT').length,1);
 save('results.json',{fixed,refusals,unknown,repeat,trace,projectId:readback.data[0].id,readback:readback.data[0].title});
 console.log('PASS',JSON.stringify({fixed:fixed.changes,refusals,writeCount:1,readback:readback.data[0].id}));
}finally{if(rpc)await rpc.close();server.close()}
