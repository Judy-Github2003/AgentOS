// Test-only driver for a disposable local Homebox account. No token on disk.
import {spawnSync} from 'node:child_process';
import {connect,hash} from './business-rpc.mjs';
import {appendFileSync, readFileSync as read,writeFileSync as write,watch,mkdirSync} from 'node:fs';
import {DatabaseSync} from 'node:sqlite';
import {join} from 'node:path';
import {randomUUID} from 'node:crypto';
import assert from 'node:assert/strict';
const [exe,inputs,site,dir,hurl]=process.argv.slice(2);
const info=JSON.parse(read(join(site,'entry.json'))),trace=JSON.parse(read(join(inputs,'trace.json')));
const bundle=join(inputs,'api.mcp.json'), pack=JSON.parse(read(bundle));
assert(/^http:\/\/127\.0\.0\.1:\d{4,5}$/.test(trace.origin));
assert.equal(trace.origin+'/',info.url);assert.equal(pack.origin,trace.origin);
assert.equal(pack.spec_sha256,hash(read(join(inputs,'trace.json'))));
const login=trace.actions.flatMap(a=>a.network||[]).find(n=>n.phase==='login'&&n.path.endsWith('/login')&&n.method==='POST');
assert.equal(login.path,'/api/v1/users/login');
const signIn=await fetch(trace.origin+login.path,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({username:info.username,password:info.password,stayLoggedIn:false}),redirect:'error'});
assert.equal(signIn.status,200);
const token=(await signIn.json()).token.replace(/^Bearer\s+/i,'');
assert(token&&!/\s/.test(token));
const id=randomUUID().slice(0,8),entity='合成盘点标签 '+id,op='direct-'+id,request='create-'+id;
const destFile=f=>join(dir,f);
mkdirSync(dir);
const save=(f,data)=>{let s=typeof data==='string'?data:JSON.stringify(data,null,2);
 for(const secret of [info.username,info.password,token])assert(!s.includes(secret),'credential in output');
 write(destFile(f),s+'\n',{flag:'wx'})};
const journal=join(site,'journal');
const log=[],events=[];
const rpc=()=>connect(exe,bundle,journal,token,(req,res)=>{
 const r=res.result?.structuredContent;
 log.push({method:req.method,id:req.id,name:req.params?.name,operation:req.params?.arguments?._operation,status:r?.status,http:r?.http,duplicate:r?.duplicate,sent:r?.sent,
 fingerprint:r?.fingerprint,bodyFields:r?.body?Object.keys(r.body):undefined,version:res.result?.serverInfo?.version,
 total:r?.data?.total,items:r?.data?.items?.map(({id,name,quantity})=>({id,name,quantity}))});
});
const add=(source,kind,value)=>{
 const e={operation:op,request,source,kind,entity,value:String(value)};
 appendFileSync(destFile('events.jsonl'),JSON.stringify(e)+'\n',{flag:events.length?'a':'wx'});
 events.push(e);
};
const ledger=()=>{const db=new DatabaseSync(join(site,'.data','homebox.db'),{readOnly:true});
 try{return db.prepare('SELECT id,name,quantity FROM entities WHERE name=?').all(entity).map(r=>({...r}))}finally{db.close()}};
const c=await rpc();let body;
try{
 const lookup=q=>c.call('inventory.search',{query_q:q});
 const template=await lookup('AOS-LAMP-054');assert.equal(template.status,'ACK');assert.equal(template.data.total,1);
 const sample=template.data.items[0];assert.equal(sample.parent.name,'Office');
 assert.equal((await lookup(entity)).data.total,0);assert.deepEqual(ledger(),[]);
 body={body_name:entity,body_quantity:14,body_parentId:sample.parent.id,body_entityTypeId:sample.entityType.id,_operation:op};
 const preview=await c.call('inventory.register',body);assert.equal(preview.status,'PREVIEW');assert(!preview.sent);
 assert.deepEqual(ledger(),[]);
 const invalid=await c.call('inventory.register',{...body,body_quantity:'14',_execute:true});assert.equal(invalid.status,'INVALID');assert(!invalid.sent);
 const changes=[];const w=watch(join(site,'.data'),(type,f)=>{if(/^homebox\.db(?:-wal|-shm)?$/.test(f))changes.push({type,file:f})});
 add('api','intent',body.body_quantity);
 try{
  const result=await c.call('inventory.register',{...body,_execute:true}).catch(()=>({status:'UNKNOWN'}));
  if(result.status!=='ACK')add('api',['REJECTED','INVALID'].includes(result.status)?'reject':'unknown',result.status);
  save('initial-receipt.json',{operation:op,request,status:result.status,http:result.http,fingerprint:result.fingerprint});
  assert.equal(result.status,'ACK','check the external ledger before retry');
  assert.equal(result.http,201);add('api','effect',body.body_quantity);
  await new Promise(r=>setTimeout(r,250));
 }finally{w.close()}
 if(changes.length)add('app','signal','directory notification');
 save('watch.json',{scope:'dedicated directory, not attribution to a process',changes});
}finally{await c.close();save('first.jsonl',log.map(r=>JSON.stringify(r)).join('\n'))}
log.length=0;
const fresh=await rpc();
try{
 const replay=await fresh.call('inventory.register',{...body,_execute:true});assert.equal(replay.duplicate,true);assert.equal(replay.sent,false);
 const conflict=await fresh.call('inventory.register',{...body,_execute:true,body_quantity:18});
 assert.equal(conflict.status,'CONFLICT');assert.equal(conflict.sent,false);
 const checked=await fresh.call('inventory.search',{query_q:entity});
 assert.equal(checked.data.total,1);const item=checked.data.items[0];
 assert.equal(item.name,entity);assert.equal(item.quantity,14);add('api','readback',item.quantity);
 const rows=ledger();assert.deepEqual(rows,[{id:item.id,name:entity,quantity:14}]);add('ledger','verify',rows[0].quantity);
 save('ledger.json',{operation:op,request,readOnly:true,rows});
 if(hurl){
   const search=pack.tools.find(x=>x.name==='inventory.search');
   assert.equal(search.method,'GET');assert(/^\/[a-zA-Z0-9/_-]+$/.test(search.path));
   const spec=['GET '+trace.origin+search.path+'?q='+encodeURIComponent(entity),
     'Authorization: Bearer {{session}}','HTTP 200','[Asserts]','jsonpath "$.total" == 1',
     'jsonpath "$.items[0].quantity" == 14','jsonpath "$.items[0].id" == "'+item.id+'"',''].join('\n');
   save('verify.hurl',spec);
   const result=spawnSync(hurl,['--no-proxy','*','--no-output','--max-time','10',destFile('verify.hurl')],
     {windowsHide:true,env:{...process.env,HURL_VARIABLE_session:token},stdio:'ignore',timeout:15000});
   save('hurl.json',{status:result.status,expectedId:item.id,expectedQuantity:14,verified:result.status===0});
   assert.equal(result.status,0,'Hurl independent HTTP verification');
 }
 // Events are flushed individually so a missing acknowledgement stays visible.
 console.log(JSON.stringify({operation:op,registered:true,duplicateBlocked:true,independent:rows.length,quantity:item.quantity,signals:events.filter(x=>x.kind==='signal').length}));
}finally{await fresh.close();save('second.jsonl',log.map(r=>JSON.stringify(r)).join('\n'))}
