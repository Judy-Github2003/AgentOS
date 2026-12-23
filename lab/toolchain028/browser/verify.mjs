import {readFileSync} from 'node:fs'
import {join} from 'node:path'
import assert from 'node:assert/strict'

function read(file){
  const text=readFileSync(join(import.meta.dirname,'evidence',file+'.json'),'utf8')
  assert(!/([?&]|&amp;)(token|csrf_token|password)=|Bearer\s|Cookie:|chrome-extension:\/\//i.test(text))
  return JSON.parse(text)
}
function noVisualTools(session,allowed){
  for(const call of session.calls)assert(allowed.includes(call.name)&&!call.error)
}
const synthetic=read('bridge-controls')
assert.equal(synthetic.controls.hiddenDetail.status,'PARTIAL')
assert.equal(synthetic.controls.hiddenDetail.authorized,true)
assert.equal(synthetic.controls.hiddenDetail.tasks.length,0)
assert.equal(synthetic.controls.changedURL.status,'NOT_AUTHORIZED')
const web=read('webmcp')
assert.equal(web.toolReturnedSameTitle,true)
assert.equal(web.semanticControl.value,web.title)
assert.equal(web.semanticControl.domClick,1)
noVisualTools(web.mcp,['browser_navigate','webmcp_read_fixture_task','browser_close'])
const inspector=read('inspector-playwright')
assert(inspector.onlyBlankOrEmpty&&inspector.count>0)
const before=read('board-empty')
assert.equal(before.bridge.result.tasks.length,0)
assert.equal(before.bridge.result.status,'OK')
assert.equal(before.mcp.ariaTaskLinks.length,0)
assert(before.bridge.result.columns.every(c=>c.expected===0&&c.observed===0))
const initial=read('inspector-rust-empty')
assert.equal(initial.status.value.status,'OK')
assert.equal(initial.lookup.value.status,'NOT_FOUND')
assert.equal(initial.lookup.value.dbRows,0)
if(process.argv.includes('--baseline')){
  console.log('OK: synthetic controls, Playwright inspector and empty board')
  process.exit(0)
}
const after=read('board')
assert.equal(after.bridge.connection.authorized,true)
assert.equal(after.bridge.result.status,'OK')
assert(after.bridge.result.columns.every(c=>Number.isInteger(c.expected)&&c.expected===c.observed))
assert.equal(after.controls.extraArgument,'INVALID')
assert.equal(after.controls.mutation,'INVALID')
assert.equal(after.controls.paused.reason,'PAUSED')
assert.equal(after.controls.otherTab.reason,'SCOPE')
assert.equal(after.controls.restored,'OK')
noVisualTools(after.mcp,['browser_navigate','browser_snapshot','browser_close'])
assert(after.mcp.matchesBoard)
const rust=read('inspector-rust')
assert.equal(rust.lookup.args.operationId,initial.lookup.args.operationId)
assert.equal(rust.status.value.status,'OK')
const events=readFileSync(join(import.meta.dirname,'../evidence/kb-028.jsonl'),'utf8').trim().split(/\r?\n/).map(s=>JSON.parse(s))
const pairs=[]
assert.notEqual(rust.lookup.value.task.id,rust.recovery.value.task.id)
assert.notEqual(rust.lookup.args.operationId,rust.recovery.args.operationId)
assert.equal(new Set(events.map(e=>e.requestId)).size,events.length)
for(const entry of [rust.lookup,rust.recovery]){
  const {task,operationId}=entry.value
  assert.equal(entry.value.status,'VERIFIED')
  assert.equal(operationId,entry.args.operationId)
  assert.equal(task.reference,operationId)
  assert.equal(entry.value.dbRows,1)
  assert.equal(entry.value.apiMatch,true)
  for(const rows of [after.bridge.result.tasks,after.mcp.ariaTaskLinks]){
    const matches=rows.filter(t=>t.id===Number(task.id)&&t.title===task.title)
    assert.equal(matches.length,1)
  }
  const history=events.filter(e=>e.operationId===operationId)
  const confirmed=history.find(e=>e.tool==='task_lookup'&&e.status==='VERIFIED')
  assert(confirmed)
  assert.deepEqual(confirmed.reply.task,task)
  const first=history.find(e=>e.tool==='task_create'&&['VERIFIED','UNKNOWN'].includes(e.status))
  assert(first)
  assert(history.indexOf(first)<history.indexOf(confirmed))
  if(entry===rust.recovery){
    assert.equal(first.status,'UNKNOWN')
    assert.equal(first.reply.retry,false)
    assert(!history.slice(history.indexOf(first)+1).some(e=>e.tool==='task_create'))
  }
  pairs.push({operationId,taskId:task.id,write:first.requestId,receipt:confirmed.requestId,initial:first.status})
}
console.log(JSON.stringify({verified:true,pairs,
  methods:['Inspector Rust MCP → Kanboard JSON-RPC + SQLite','Playwright ARIA','MV3 bridge DOM'],
  scope:'Joined by task ID and title. Browser paths share the same public board.'}))
