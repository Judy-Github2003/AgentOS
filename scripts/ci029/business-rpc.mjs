import fs from 'node:fs';
import {spawn} from 'node:child_process';
import {createInterface} from 'node:readline';
import {createHash} from 'node:crypto';
import {once} from 'node:events';
export const hash=b=>createHash('sha256').update(b).digest('hex');
export async function connect(exe,pack,journal,token='',log=()=>{}){
 const args=['serve','--pack',pack,'--digest',hash(fs.readFileSync(pack)),'--journal',journal];
 const child=spawn(exe,args,{env:{...process.env,AGENTOS_BUSINESS_TOKEN:token},stdio:['pipe','pipe','inherit'],windowsHide:true});
 const done=once(child,'exit');const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]();
 let id=0;
 async function rpc(method,params){
   const req={jsonrpc:'2.0',id:++id,method,params};
   child.stdin.write(JSON.stringify(req)+'\n');
   const {value}=await lines.next();
   if(!value)throw Error('server closed');
   const res=JSON.parse(value);
   if(res.id!==id||res.error)throw Error('invalid response');
   log(req,res);return res.result;
 }
 const init=await rpc('initialize',{protocolVersion:'2025-06-18',clientInfo:{name:'AgentOS-QA',version:'0.4.6'},capabilities:{}});
 child.stdin.write(JSON.stringify({jsonrpc:'2.0',method:'notifications/initialized'})+'\n');
 const {tools}=await rpc('tools/list',{});
 return {init,tools,call:async(name,args)=>(await rpc('tools/call',{name,arguments:args})).structuredContent,
    close:async()=>{child.stdin.end();const [code]=await done;if(code)throw Error('MCP exit '+code)}};
}
