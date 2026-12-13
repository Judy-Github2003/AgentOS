import assert from 'node:assert/strict'
import {join} from 'node:path'

import {spawnSync} from 'node:child_process'
import {stage,dir} from './runtime.mjs'

const inspector=join(stage,'inspect/node_modules/@modelcontextprotocol/inspector/clients/launcher/build/index.js')
function node(...args) {
  const child=spawnSync(process.execPath,args,{encoding:'utf8',cwd:dir,timeout:30000,windowsHide:true,
    env:{...process.env,HOME:dir,USERPROFILE:dir,MCP_CATALOG_PATH:undefined}})
  if(child.status!==0)throw Error('Inspector or local server failed. Exit '+child.status)
  return child.stdout.trim()
}
const version=node(inspector,'--cli','--version')
const cli=join(dir,'inspector-session.json')
function inspect(server,method,name,args={}) {
  assert(['tools/list','tools/call'].includes(method))
  if(method==='tools/call')assert(server==='kb'?['board_status','task_lookup'].includes(name):name==='browser_tabs')
  const options=[inspector,'--cli','--config',cli,'--server',server,'--method',method]
  if(name)options.push('--tool-name',name)
  const inputs=Object.entries(args)
  if(inputs.length)options.push('--tool-arg',...inputs.map(([k,v])=>k+'='+v))
  return JSON.parse(node(...options))
}
export {inspector,node,inspect,version,cli}
