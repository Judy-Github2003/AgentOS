import assert from 'node:assert/strict'
import {join,relative} from 'node:path'
import {readFileSync,writeFileSync} from 'node:fs'
import {stage,dir,mcp,chrome,flags,hash,save} from './runtime.mjs'
import {inspector,node,inspect,version,cli} from './inspector-client.mjs'

const config=join(dir,'pw-config.json')
writeFileSync(config,JSON.stringify({browser:{browserName:'chromium',isolated:true,
  launchOptions:{headless:true,executablePath:chrome,chromiumSandbox:true,args:flags}}}))
writeFileSync(cli,JSON.stringify({mcpServers:{pw:{command:process.execPath,env:{TEMP:dir,TMP:dir,LOCALAPPDATA:process.env.LOCALAPPDATA,USERPROFILE:process.env.USERPROFILE,SystemRoot:process.env.SystemRoot,APPDATA:process.env.APPDATA},args:[
  mcp,'--config',config,'--allowed-origins','http://127.0.0.1:18285','--output-dir',dir,'--image-responses','omit']
}}}))
const list=inspect('pw','tools/list').tools
assert(list.some(t=>t.name==='browser_tabs'))
const tabs=inspect('pw','tools/call','browser_tabs',{action:'list'})
assert(!tabs.isError)
const text=tabs.content.map(v=>v.text).join('\n')
assert(/about:blank|No open tabs/i.test(text))
save('inspector-playwright',{
  node:process.versions.node,
  inspector:{path:relative(stage,inspector),version,sha256:hash(readFileSync(inspector))},
  playwright:{path:relative(stage,mcp),version:node(mcp,'--version'),sha256:hash(readFileSync(mcp))},
  server:'Playwright MCP, isolated profile',count:list.length,
  methods:['tools/list','tools/call browser_tabs action=list'],onlyBlankOrEmpty:true
})
