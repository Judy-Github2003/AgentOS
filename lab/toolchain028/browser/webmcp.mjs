import http from 'node:http'
import {once} from 'node:events'
import assert from 'node:assert/strict'
import {local,chrome,flags,playMcp,save,run} from './runtime.mjs'

const title='QA-'+run.slice(0,8)
const requests=[]
const server=http.createServer((req,res)=>{
  if(req.method!=='GET'||req.url!=='/fixture'){res.writeHead(404).end();return}
  requests.push({method:req.method,path:req.url})
  res.writeHead(200,{'content-type':'text/html; charset=utf-8','cache-control':'no-store'})
  res.end('<!doctype html><title>AgentOS Lab</title><link rel="icon" href="data:,">'+
    '<button type="button" onclick="document.querySelector(\'output\').textContent=readTitle()">显示任务</button><output></output>'+
    '<script>function readTitle(){return "'+title+'"};const mc=document.modelContext??navigator.modelContext;'+
    'if(mc?.registerTool){mc.registerTool({name:"read_fixture_task",description:"Read synthetic task. No changes.",'+
    'inputSchema:{type:"object",properties:{},additionalProperties:false},annotations:{readOnlyHint:true},'+
    'execute:async()=>({content:[{type:"text",text:readTitle()}]})})}</script>')
})
server.listen(0,'127.0.0.1')
await once(server,'listening')
const url='http://127.0.0.1:'+server.address().port+'/fixture'
try {
  const browser=await local('playwright').chromium.launch({headless:true,executablePath:chrome,chromiumSandbox:true,args:flags})
  const result={fixture:'synthetic-only',title,chrome:browser.version(),requests}
  try {
    const page=await browser.newPage()
    await page.goto(url)
    result.defaultChrome=await page.evaluate(()=>{
      const mc=document.modelContext??navigator.modelContext
      return {isSecureContext,owner:document.modelContext?'document':navigator.modelContext?'navigator':null,
        register:typeof mc?.registerTool,get:typeof mc?.getTools}
    })
    await page.getByRole('button',{name:'显示任务'}).evaluate(button=>button.click())
    result.semanticControl={domClick:1,simulatedMouseOrKeyboard:0,value:await page.locator('output').innerText()}
    assert.equal(result.semanticControl.value,title)
  } finally {await browser.close()}
  await playMcp(url,async(call,session,refresh)=>{
    result.mcp=session
    await call('browser_navigate',{url})
    const listing=await refresh()
    result.fixtureToolListed=listing.includes('webmcp_read_fixture_task')
    if(result.fixtureToolListed){
      const response=await call('webmcp_read_fixture_task')
      result.toolReturnedSameTitle=response.includes(title)
      assert(result.toolReturnedSameTitle)
    }
    await call('browser_close')
    result.experimentalFlag='--enable-features=WebMCP'
    save('webmcp',result)
  },true)
} finally {server.close()}
