import assert from 'node:assert/strict'
import {join} from 'node:path'
import {readFileSync,writeFileSync} from 'node:fs'
import {stage,dir,hash,save} from './runtime.mjs'
import {inspect,version,cli} from './inspector-client.mjs'
const command=join(stage,'../bin/agentos-kanboard.exe')
const operationId='kb-028-01'
const env={LOCALAPPDATA:process.env.LOCALAPPDATA,TEMP:dir,TMP:dir,SystemRoot:process.env.SystemRoot}
writeFileSync(cli,JSON.stringify({mcpServers:{kb:{command,args:['mcp'],env}}}))
const tools=inspect('kb','tools/list').tools
const names=tools.map(t=>t.name)
assert(names.includes('board_status')&&names.includes('task_lookup'))
function read(tool,args) {
  assert.equal(tools.find(t=>t.name===tool)?.annotations?.readOnlyHint,true)
  const raw=inspect('kb','tools/call',tool,args)
  assert(!raw.isError)
  const value=raw.structuredContent??JSON.parse(raw.content.find(t=>t.type==='text').text)
  return {tool,args,sha256:hash(JSON.stringify(value)),keys:Object.keys(value),value}
}
const status=read('board_status',{})
const lookup=read('task_lookup',{operationId})
const recovery=lookup.value.status==='VERIFIED'?read('task_lookup',{operationId:'kb-028-02'}):undefined
const evidence={inspector:version,server:'agentos-kanboard.exe mcp',
  binarySha256:hash(readFileSync(command)),names,status,lookup,recovery}
assert(!/password|authorization|secret|token|cookie|https?:\/\/|[a-z]:\\\\/i.test(JSON.stringify([status,lookup,recovery])))
save(lookup.value.status==='NOT_FOUND'?'inspector-rust-empty':'inspector-rust',evidence)
