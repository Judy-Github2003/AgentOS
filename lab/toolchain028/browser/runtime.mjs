import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {createInterface} from 'node:readline'
import {createRequire} from 'node:module'
import {mkdirSync, readFileSync, writeFileSync} from 'node:fs'
import {join,resolve} from 'node:path'
import {randomUUID,createHash} from 'node:crypto'
import assert from 'node:assert/strict'

export const run = randomUUID()
export const stage = resolve(process.env.LOCALAPPDATA,'AgentOS-Discovery-Lab/integration-028/browser')
export const chrome = join(process.env.ProgramFiles,'Google/Chrome/Application/chrome.exe')
export const source = import.meta.dirname
export const origin = 'http://127.0.0.1:18285'
export const local = createRequire(join(stage,'fast/package.json'))
export const mcp = join(stage,'fast/node_modules/@playwright/mcp/cli.js')
export const hash = value => createHash('sha256').update(value).digest('hex')
export const flags = ['--disable-background-networking','--disable-component-update','--disable-sync',
  '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1','--no-proxy-server']
export const dir = join(stage,'tmp',run)
mkdirSync(dir,{recursive:true})
for (const name of ['TMP','TEMP','TMPDIR']) process.env[name]=dir
process.chdir(stage)
export function save(name,value) {
  const data = JSON.stringify({run,at:new Date().toISOString(),...value},null,2)
  assert(!/([?&]|&amp;)(token|csrf_token|password)=|Bearer\s|Cookie:/i.test(data))
  writeFileSync(join(source,'evidence',name+'.json'),data+'\n')
  console.log(data)
}
export function boardURL() {
  const u=new URL(readFileSync(join(stage,'board.url'),'utf8').trim())
  assert.equal(u.origin,origin)
  assert(!u.username&&!u.password&&!u.hash&&['/','/index.php'].includes(u.pathname))
  const p=u.searchParams
  assert.deepEqual([...p.keys()].sort(),['action','controller','token'])
  assert.equal(p.get('action'),'readonly')
  assert.equal(p.get('controller'),'BoardViewController')
  assert(/^[a-zA-Z0-9_-]{8,128}$/.test(p.get('token')))
  return u.href
}

// Strict stdio client. No free-form JS, visual or input action is callable.
export async function playMcp(url,callback,experiment=false) {
  const config=join(dir,'playwright.json')
  writeFileSync(config, JSON.stringify({browser:{browserName:'chromium',isolated:true,
    launchOptions:{headless:true,executablePath:chrome,chromiumSandbox:true,args:experiment?[...flags,'--enable-features=WebMCP']:flags}}}))
  const child=spawn(process.execPath,[mcp,'--config',config,'--output-dir',dir,'--allowed-origins',
    new URL(url).origin,'--block-service-workers','--image-responses','omit','--codegen','none',
    '--redact-url-params','token,csrf_token','--timeout-navigation','12000'],{
      windowsHide:true,cwd:stage,stdio:['pipe','pipe','ignore']})
  const waiting=new Map(),calls=[]
  let id=0
  const send=data=>child.stdin.write(JSON.stringify({jsonrpc:'2.0',...data})+'\n')
  createInterface({input:child.stdout}).on('line',line=>{
    const msg=JSON.parse(line),handler=waiting.get(msg.id)
    if(handler)handler(msg)
  })
  child.on('exit',()=>{for(const handler of waiting.values())handler({error:{code:'EXIT'}})})
  function request(method,params={}) {
    const key=++id
    return new Promise((ok,fail)=>{
      const timer=setTimeout(()=>{waiting.delete(key);fail(Error('MCP timeout '+method))},25000)
      waiting.set(key,msg=>{
        clearTimeout(timer);waiting.delete(key)
        if(msg.error)fail(Error('MCP '+method+' failed '+msg.error.code))
        else ok(msg.result)
      })
      send({method,id:key,params})
    })
  }
  try {
    const init=await request('initialize',{protocolVersion:'2025-11-25',capabilities:{},
      clientInfo:{name:'agentos-lab-read',version:'0.2.8'}})
    send({method:'notifications/initialized'})
    const tools=(await request('tools/list')).tools.map(t=>t.name)
    async function call(name,args={}) {
      assert(['browser_navigate','browser_snapshot','webmcp_read_fixture_task','browser_close'].includes(name))
      if(name==='browser_navigate')assert(args.url===url)
      if(name==='webmcp_read_fixture_task')assert.deepEqual(args,{})
      assert(tools.includes(name))
      const result=await request('tools/call',{name,arguments:args})
      calls.push({id,name,error:!!result.isError})
      assert(result.content.every(p=>p.type==='text'))
      if(result.isError)throw Error(name+' failed')
      return result.content.map(p=>p.text).join('\n')
    }
    const refresh=async()=>{tools.splice(0,tools.length,...(await request('tools/list')).tools.map(t=>t.name));return tools.filter(n=>n.startsWith('webmcp_'))}
    return await callback(call,{server:init.serverInfo,protocol:init.protocolVersion,tools:tools.length,calls},refresh)
  } finally {
    child.stdin.end()
    if(child.exitCode===null) {
      const timer=setTimeout(()=>child.kill(),5000)
      await once(child,'exit')
      clearTimeout(timer)
    }
  }
}
