// Evidence driver for a fresh isolated account, not bundled with Studio.
import {connect} from './business-rpc.mjs';
import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
const [exe,bundle,account,journal,log,tool,params]=process.argv.slice(2);
const {username,password,url}=JSON.parse(fs.readFileSync(account,'utf8').replace(/^\uFEFF/,''));
const pack=JSON.parse(fs.readFileSync(bundle));
assert.equal(new URL(url).origin,pack.origin);
assert(username&&password);
process.env.AGENTOS_WEB_USER=username;process.env.AGENTOS_WEB_PASSWORD=password;
const f=fs.openSync(log,'wx',0o600);
const active=await connect(exe,bundle,journal,'',(req,res)=>{
 const payload=JSON.stringify({req,res});if(payload.includes(password)||payload.includes(username))throw Error('credential in response');
 fs.writeFileSync(f,payload+'\n')
});
try{
 assert.deepEqual(active.tools.map(t=>t.name),pack.tools.map(t=>t.name));
 const result=await active.call(tool,JSON.parse(params));
 console.log(JSON.stringify(result));
}finally{await active.close();fs.closeSync(f)}
