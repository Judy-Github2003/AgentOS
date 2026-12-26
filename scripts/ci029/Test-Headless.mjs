// Run against an extracted official Studio bundle. No UI, credential or online dependency.
import { strict as assert } from 'node:assert';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, rmdirSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
const root=resolve(process.argv[2]);
const version=process.argv[3];
const home=mkdtempSync(join(tmpdir(),'agentos-headless-'));
const studio=join(root,'AgentOS-Studio.exe');
const mcp=join(root,'labs/notion/agentos-notion-mcp.exe');
const sentinel = 'INVALID TOKEN NEVER ECHO';
const options={cwd:home,windowsHide:true,encoding:'utf8',timeout:30000,maxBuffer:4*1024*1024,env:{...process.env,LOCALAPPDATA:home}};
let invocations=0;
function run(binary,args,input,expected=0){
  const p=spawnSync(binary,args,{...options,input});
  assert.ifError(p.error);
  assert.equal(p.status,expected, 'exit code for '+args[0]+' '+(args[1]??''));
  assert.equal(p.stderr,'');
  assert(!p.stdout.includes(sentinel));
  ++invocations;
  return p.stdout;
}
function api(args,input='',expected=0){
  const data=JSON.parse(run(studio,['--api',...args],input,expected));
  assert.equal(data.ok,expected===0);
  assert.equal(data.version,version);
  return data.ok?data.result:data.error;
}
function tools(manage) {
  const frames=[
    {id:1,method:'initialize',params:{protocolVersion:'2025-06-18',capabilities:{},clientInfo:{name:'qa',version:'1'}}},
    {method:'notifications/initialized'},
    {id:2,method:'tools/list'},
    ...['notion_status','notion_test','notion_sync','notion_enable','notion_connect','notion_disconnect'].map((name,k)=>({id:3+k,method:'tools/call',params:{name,arguments:{}}}))
  ];
  const stream=frames.map(r=>JSON.stringify({jsonrpc:'2.0',...r})+'\n').join('');
  const rows=run(mcp,manage?['--manage']:[],stream).trim().split('\n').map(x=>JSON.parse(x));
  assert.equal(rows.length,8);
  const names=rows[1].result.tools.map(t=>t.name);
  assert.deepEqual(names,['notion_skill_search','notion_skill_read',...(manage?['notion_status','notion_test','notion_sync']:[])]);
  for (const row of rows.slice(manage?5:2)) assert.equal(row.error.code,-32602);
  if (manage) {
    const s=rows[2].result.structuredContent;
    assert.equal(s.state,'unconfigured');
    assert.equal(s.builtinCount,21);
    assert.equal(s.checkedOnline,false);
    for (const key of ['items','token','mcpPath','markdown']) assert(!Object.hasOwn(s,key));
    assert(rows[3].result.isError&&rows[4].result.isError);
  }
  return names.length;
}
const contract=api(['capabilities']);
assert.equal(new Set(contract.methods.map(x=>x.name)).size,30);
assert.deepEqual(contract.desktopMcp.tools,["desktop_status","desktop_observe","desktop_guide","desktop_preview","desktop_recipes","desktop_resolve","desktop_progress","desktop_pause","desktop_resume","desktop_run","desktop_stop"]);
assert.deepEqual(contract.windowsMcp.tools,['pad_status','pad_search_actions','pad_validate_robin']);
for(const args of [['pad.run'],['pad.status','extra'],['pad.validate','file'],['pad.search','']])assert.equal(api(args,'',2).code,'INVALID_REQUEST');
assert.deepEqual(contract.remoteMcp.services,['openapi','calculator','editor','workspaces']);
assert.deepEqual(api(['remote.list']).nodes,[]);
assert.equal(api(['remote.verify','--stdin'],'{"action":"remove"}',2).code,'INVALID_REQUEST');
assert.equal(api(['remote.save','--stdin'],JSON.stringify({node:{name:"bad",user:"bad",host:"-V",port:22,root:"/tmp/app"}}),1).code,'OPERATION_FAILED');
const status=api(['notion.status']);
assert.equal(status.state,'unconfigured');
assert.equal(status.checkedOnline,false);
for(const method of ['notion.sync','notion.test'])assert.equal(api([method],'',3).code,'NOT_CONFIGURED');
assert.deepEqual(readdirSync(home),[]);
const entries=api(['notion.list','local']);
assert.equal(entries.count,21);
assert.equal(new Set(entries.items.map(i=>i.id)).size,21);
for (const {id,version,name} of entries.items) {
  const data=api(['notion.preview',id,version]);
  assert.equal(data.executionAllowed,false);
  assert(data.skill.markdown.includes(name));
  assert.equal(data.skill.version,version);
}
const item=entries.items[0];
api(['notion.preview',item.id,'0'.repeat(64)],'',1);
api(['notion.connect',sentinel],'',2);
api(['notion.disconnect'],'',2);
api(['notion.replace','--stdin'],sentinel,2);
api(['notion.list','unknown'],'',2);
api(['openapi.inspect','--stdin'],'https://example.invalid',1);
const spec={openapi:'3.0.3',info:{title:'Synthetic',version:'1'},paths:{'/receipt':{get:{operationId:'readReceipt',responses:{200:{description:'OK'}}}}}};
const parsed=api(['openapi.inspect','--stdin'],JSON.stringify(spec));
assert(JSON.stringify(parsed).includes('readReceipt'));
const catalog=api(['environment.catalog']);
assert(catalog.length>0);
assert(api(['environment.dependencies',catalog[0].id]).order.includes(catalog[0].id));
const list=api(['tools.list']);
assert.equal(list.items.length,6);
for(const tool of list.items){
  assert.equal(tool.installed,true);
  assert.equal(api(['tools.test',tool.id]).verified,true);
}
const normal=tools(false),managed=tools(true);
api(['notion.connect','--stdin'],sentinel,1);
assert(!existsSync(join(home,'AgentOS-Studio','notion-v1','library.dpapi')));
assert(existsSync(join(root,'Connect-Notion.ps1')));
const check=spawnSync('pwsh.exe',['-NoProfile','-NonInteractive','-Command',
  "$ErrorActionPreference='Stop';try {& $env:AGENTOS_TEST_SETUP -Token (ConvertTo-SecureString 'INVALID/TOKEN/LOCAL' -AsPlainText -Force);exit 9} catch {if ($_.Exception.Message -match 'Notion.*Bearer'){exit 0};exit 10}"],
  {...options,env:{...options.env,AGENTOS_TEST_SETUP:join(root,'Connect-Notion.ps1')}});
assert.ifError(check.error);
assert.equal(check.status,0,'masked setup must reject malformed credentials locally');
assert(!existsSync(join(home,'AgentOS-Studio','notion-v1','library.dpapi')));
const cache=join(home,'AgentOS-Studio','notion-v1');
if(existsSync(cache)){
  const {unlinkSync}=await import('node:fs');
  if(existsSync(join(cache,'writer.lock')))unlinkSync(join(cache,'writer.lock'));
  rmdirSync(cache);
  rmdirSync(join(home,'AgentOS-Studio'));
}
rmdirSync(home);
console.log(JSON.stringify({version,invocations,methods:contract.methods.length,skillPreviews:entries.count,packagedTools:list.items.length,normal,managed,isolated:true,onlineCredentials:false,passed:true}));
