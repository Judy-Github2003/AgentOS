const fs = require('node:fs'), { spawn }=require('node:child_process'), rl=require('node:readline');
const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
async function main(){
 const dir=process.argv[2], auth=process.argv.includes('--auth');
 fs.mkdirSync(dir);
 const child=spawn(process.execPath,[...(auth?['--require','./lab-login.cjs']:[]),process.argv.includes('--v46')?'browser046/agentos-browser.cjs':'browser/agentos-browser.cjs'],{stdio:['pipe','pipe','inherit']});
 const it=rl.createInterface({input:child.stdout})[Symbol.asyncIterator]();
 let id=0;
 async function rpc(method,params={}){
    const req={jsonrpc:'2.0',method,id:++id,params};
    child.stdin.write(JSON.stringify(req)+'\n');
    const line=await it.next();
    if(line.done)throw Error('child stopped');
    const r=JSON.parse(line.value);
    fs.appendFileSync(dir+'/browser.jsonl',JSON.stringify({req,r})+'\n');
    if(!r.result||r.result.isError)throw Error(JSON.stringify(r.error||r.result.content));
    return r.result
 }
 try{
  await rpc('initialize',{protocolVersion:'2025-06-18',capabilities:{},clientInfo:{name:'qa',version:'0.4.6'}});
  const tools=(await rpc('tools/list')).tools;
  const instance_id=tools[0].inputSchema.properties.instance_id.const;
  const action=async (name,args={})=>(await rpc('tools/call',{name:'browser.'+name,arguments:{instance_id,...args}})).structuredContent.data;
  const save=(k,d)=>{fs.writeFileSync(dir+'/'+k+'.json',JSON.stringify(d,null,2));console.log(k,d.title,d.controls.map(c=>c.name+'|'+c.role).join(',').slice(0,800))};
  const observe=async k=>{await wait(1650);const d=await action('observe');save(k,d);return d};
  await action('open',{url:'http://127.0.0.1:18463/'});
  let first=await observe('first');
  if(auth){
    if(process.argv.includes('--learn')){
      const c=first.controls.find(c=>c.role==='textbox'&&c.name==='Add a task…');
      const {locator}=await action('learn',{ref:c.ref,aliases:JSON.stringify(['New task title'])});
      fs.writeFileSync(dir+'/locator.json',locator);
      const fresh=await observe('refreshed'); first=fresh;
      const exact=await action('resolve',{locator});
      if(exact.status!=='exact'||exact.ref===c.ref||!fresh.controls.some(x=>x.ref===exact.ref))throw Error('stale locator');
    }
    if(process.argv.includes('--change')){
     const {learn,resolve}=require('./semantic-match.cjs');
     const baseline=JSON.parse(fs.readFileSync('auth02/first.json'));
     const old=baseline.controls.find(c=>c.name==='Add a task…'&&c.role==='textbox');
     const loc=learn(baseline,old.ref,['New task title']);
     const match=process.argv.includes('--v46')?
       await action('resolve',{locator:fs.readFileSync('baseline46/locator.json','utf8')}):resolve(first,loc);
     fs.writeFileSync(dir+'/match.json',JSON.stringify({loc,match},null,2));
     console.log(match.status,match.reason);
     if(process.env.LAB_CHANGE==='ambiguous'){
       if(match.status!=='ambiguous'||match.ref)throw Error('ambiguity not blocked');return;
     }
     if(match.status!=='recovered')throw Error('unresolved');
     const value=process.argv.includes('--v46')?'浏览器二次验收-046':'浏览器验收-046';
     if(first.text.includes(value))throw Error('existing task');
     await action('fill',{ref:match.ref,value});
     const form=await observe('filled');
     const buttons=form.controls.filter(c=>c.role==='button'&&c.name==='Add'&&c.actions.includes('invoke'));
     if(buttons.length!==1||!form.controls.some(c=>c.value===value))throw Error('form not confirmed');
     await action('invoke',{ref:buttons[0].ref});
     const after=await observe('submitted');
     if(after.controls.filter(c=>c.role==='link'&&c.name===value).length!==1)throw Error('UNKNOWN, do not resubmit');
     return
    }
    const proj=first.controls.filter(c=>c.name.startsWith('深圳项目交付 · flow01 Shared')&&c.actions.includes('invoke'));
    if(proj.length===1){
      await action('invoke',{ref:proj[0].ref});const board=await observe('board');
      if(process.argv.includes('--check'))for(const s of ['需求确认','环境部署','客户验收'])if(!board.text.includes(s))throw Error('task missing');
    }else if(process.argv.includes('--check'))throw Error('project ambiguous');
  }
 }finally{const done=require('node:events').once(child,'exit');child.stdin.end();if((await done)[0]!==0)throw Error('unclean shutdown')}
}
main().catch(e=>{console.error(e.message);process.exitCode=1})
