'use strict';
const assert = require('node:assert/strict');
const {spawn} = require('node:child_process');
const {createInterface} = require('node:readline');
const wait=ms=>new Promise(done=>setTimeout(done,ms));

function client(exe,opts,record){
  const process=spawn(exe,['--desktop-agent-mcp'],opts);
  const pending=new Map();
  let serial=0;
  createInterface({input:process.stdout}).on('line',line=>{
    const msg=JSON.parse(line);
    const entry=pending.get(msg.id);
    if(entry)entry(msg);
    pending.delete(msg.id);
  });
  function rpc(method,params){
    const id=++serial;
    return new Promise((resolve,reject)=>{
      const timer=setTimeout(()=>reject(Error('no desktop response')),16000);
      pending.set(id,msg=>{clearTimeout(timer);resolve(msg)});
      process.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n');
    });
  }
  async function call(method,args={},expected){
    const name='desktop_'+method;
    const msg=await rpc('tools/call',{name,arguments:args});
    const result=msg.result;
    const data=result?.structuredContent;
    record({id:msg.id,name,data,error:result?.isError?result.content[0].text:msg.error});
    if(expected){
      assert(result?.isError && result.content[0].text===expected,JSON.stringify(msg));
      return;
    }
    assert(result&&(!result.isError || (method==='click' && data?.status==='UNKNOWN')),JSON.stringify(msg));
    return data;
  }
  async function init(){
    const ack=await rpc('initialize',{protocolVersion:'2025-06-18',clientInfo:{name:'native054',version:'0.5.4'},capabilities:{}});
    assert(ack.result,JSON.stringify(ack));
    process.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n');
    const list=await rpc('tools/list',{});
    const names=list.result.tools.map(t=>t.name);
    for(const m of ['windows','connect','inspect','learn','resolve','preview','batch','click'])
      assert(names.includes('desktop_'+m));
    record({server:ack.result.serverInfo,tools:names.length});
  }
  return {call,init,close:()=>process.stdin.end()};
}
module.exports={wait,client};
