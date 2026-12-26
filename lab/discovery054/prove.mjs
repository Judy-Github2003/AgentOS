// Integration verifier for the isolated Windows File Browser fixture.
import fs from 'node:fs';
import path from 'node:path';
import {randomBytes} from 'node:crypto';
import assert from 'node:assert/strict';
import {connect} from '../../scripts/ci029/business-rpc.mjs';
const [exe,bundle,privateRoot,fixture,out]=process.argv.slice(2);
const json = (file,obj)=>fs.writeFileSync(path.join(out,file),JSON.stringify(obj,null,2)+'\n',{flag:'wx'});
const {username,password,url}=JSON.parse(fs.readFileSync(path.join(privateRoot,'entry.json')));
const pack=JSON.parse(fs.readFileSync(bundle));
assert.equal(pack.origin,new URL(url).origin);
assert.equal(pack.tools[0].name,'workflow.submit');
assert.equal(pack.tools[1].name,'workflow.verify');
assert.deepEqual(pack.tools[0].inputSchema.required,['field1','_operation']);
assert(pack.loginEffects.every(e=>e.method==='POST'&&e.path==='/api/login'));
assert.equal(pack.tools[0].effects.length,1);
assert.equal(pack.tools[0].effects[0].method,'POST');
assert(!fs.lstatSync(fixture).isSymbolicLink());
const journal=path.join(privateRoot,'journal');
const id=randomBytes(4).toString('hex'), item='归档核验'+id, operation='web-'+id,request='web-r-'+id;
const args={field1:item,_operation:operation};
const events=[];
const note=(source,kind,value)=>events.push({operation,request,entity:item,source,kind,value});
const list=()=>fs.readdirSync(fixture,{withFileTypes:true}).map(x=>{assert(x.isDirectory()&&!x.isSymbolicLink());return x.name}).sort();
const before=list();
assert(!before.includes(item));
const goal='directory-present';
note('browser','intent',goal);
process.env.AGENTOS_WEB_USER=username;
process.env.AGENTOS_WEB_PASSWORD=password;
async function invoke(step,tool,params){
  const log=fs.openSync(path.join(out,step+'.jsonl'),'wx');
  const session=await connect(exe,bundle,journal,'',(req,res)=>{
    const data=JSON.stringify({req,res});
    assert(!data.includes(username)&&!data.includes(password));
    fs.writeFileSync(log,data+'\n');
  });
  try{
    const result=await session.call(tool,params);
    console.log(step,result.status,result.reason||'');
    return result;
  }finally{await session.close();fs.closeSync(log)}
}
const preview=await invoke('01-preview','workflow.submit',args);
assert.equal(preview.status,'PREVIEW');
assert.equal(preview.sent,false);
assert.deepEqual(before,list());
const submitted=await invoke('02-submit','workflow.submit',{...args,_execute:true});
assert.equal(submitted.status,'ACK');
assert.equal(submitted.sent,true);
assert.equal(submitted.observed.length,1);
assert.equal(submitted.reads.at(-1).value,item);
note('browser','effect',goal);
const verified=await invoke('03-verify','workflow.verify',{field1:item});
assert.equal(verified.status,'ACK');
assert.equal(verified.sent,false);
assert.equal(verified.reads.at(-1).value,item);
note('browser','readback',goal);
const duplicate=await invoke('04-repeat','workflow.submit',{...args,_execute:true});
assert.equal(duplicate.duplicate,true);
assert.equal(duplicate.sent,false);
const refused=await invoke('05-guard','workflow.submit',{...args,_operation:operation+'-guard',_execute:true});
assert.equal(refused.status,'REJECTED');
assert.equal(refused.reason,'EXISTS');
assert.equal(refused.sent,false);
const after=list();
assert.deepEqual(after,[...before,item].sort());
assert.deepEqual(fs.readdirSync(path.join(fixture,item)),[]);
note('ledger','verify',goal);
json('filesystem.json',{before,after,operation,request,created:item,empty:true,singleAddition:true,otherEntriesUnchanged:true,check:'list of directory names and existence, not contents of pre-existing directories'});
json('result.json',{passed:true,operation,request,entity:item,generatedTools:pack.tools.map(t=>t.name),heldOut:!JSON.stringify(pack).includes(item),
 loginRequests:submitted.loginRequests,observed:submitted.observed,independentReadback:true,noResend:true,rejectedExisting:true});
fs.writeFileSync(path.join(out,'events.jsonl'),events.map(e=>JSON.stringify(e)+'\n').join(''),{flag:'wx'});