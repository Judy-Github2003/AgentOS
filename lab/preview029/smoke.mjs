// Tests only local tools, with no client reconfiguration, browser or external network.
import {spawnSync} from 'node:child_process'
import {readFileSync, mkdtempSync, copyFileSync, writeFileSync} from 'node:fs'
import {join} from 'node:path'
import {tmpdir} from 'node:os'
import {createHash} from 'node:crypto'
import assert from 'node:assert/strict'
const root=import.meta.dirname
function run(name,args=[],input='',cwd=root){
 const r=spawnSync(join(root,...name.split('/')),args,{input,encoding:'utf8',timeout:30000,cwd,windowsHide:true})
 assert.equal(r.status,0,name+' failed '+(r.error?.code??r.status))
 return r.stdout.trim()
}
const manifest=readFileSync(join(root,'SHA256SUMS.txt'),'utf8').trim().split(/\r?\n/)
for(const line of manifest){
 const m=line.match(/^([0-9a-f]{64})  ([^:]+)$/)
 assert(m&&!m[2].startsWith('/')&&!m[2].includes('\\')&&!m[2].includes('..'))
 assert.equal(createHash('sha256').update(readFileSync(join(root,m[2]))).digest('hex'),m[1],m[2])
}
const servers=[
 ['catalog/agentos-4399.exe',[],['catalog_lookup']],
 ['stock/agentos-online-stock.exe',[],['inventory_shortage']],
 ['clash/agentos-clash-read.exe',[],['clash_status']],
 ['signals/agentos-win-signals.exe',['mcp'],['desktop_notification_status','desktop_signal_evidence']]
]
for (const [exe,args,names] of servers){
 const requests=[
  ['initialize',{protocolVersion:'2025-06-18',capabilities:{},clientInfo:{name:'offline-check',version:'1'}}],
  ['tools/list',{}],['tools/call',{name:names[0],arguments:{invalidInput:true}}],
  ['tools/call',{name:'not_a_tool',arguments:{}}]
 ]
 if(names.length===2)requests.push(['tools/call',{name:names[1],arguments:{}}])
 const input=requests.map(([method,params],n)=>JSON.stringify({jsonrpc:'2.0',id:n+1,method,params})).join('\n')+'\n'
 const rows=run(exe,args,input).split(/\r?\n/).map(s=>JSON.parse(s))
 assert.deepEqual(rows.map(x=>x.id),requests.map((_,i)=>i+1))
 assert.equal(rows[0].result.protocolVersion,'2025-06-18')
 assert.deepEqual(rows[1].result.tools.map(t=>t.name),names)
 for (const row of rows.slice(2,4))assert.equal(row.error.code,-32602)
 if(rows.length===5){
  const v=rows[4].result.structuredContent
  assert.equal(v.mode,'no_receipts_packaged')
  assert.equal(v.weixin.unreadCount,null)
  assert.equal(v.weixin.messageContent,'UNVERIFIED')
 }
 console.log('OK',...names)
}
const eb=JSON.parse(run('ebpf-user/agentos-ebpf-user-check.exe'))
assert(eb.passed&&eb.cases.length===6&&!eb.kernel)
const dir=mkdtempSync(join(tmpdir(),'agentos-objects-'))
for(const f of ['fixture.exe','judge.exe','score.mjs','checks.mjs'])copyFileSync(join(root,'objects',f),join(dir,f))
for(const i of [1,2]){
 run('objects/fixture.exe',[String(i)],'',dir)
 const r=run('objects/judge.exe',i===1?['round-1.txt']:['round-1.txt','round-2.txt'],'',dir)
 writeFileSync(join(dir,i===1?'discovery.json':'judgment.json'),r+'\n')
}
function localNode(file){
 const r=spawnSync(process.execPath,[file],{cwd:dir,windowsHide:true,timeout:30000,encoding:'utf8'})
 assert.equal(r.status,0,file)
 return JSON.parse(r.stdout)
}
const a=localNode('score.mjs'),b=localNode('checks.mjs')
assert(a.ok&&a.matched===16&&a.disagreements===0&&b.runs.length===8)
console.log(JSON.stringify({ok:true,hashes:manifest.length,servers:servers.length,tools:5,rejected:8,objectScenarios:a.matched,replayChecks:b.runs.length,syntheticFilterCases:eb.cases.length}))
