import assert from 'node:assert/strict'
import {join} from 'node:path'
import {mkdirSync,readFileSync,writeFileSync} from 'node:fs'
import {chrome,local,source,dir,origin,boardURL,hash,flags,playMcp,save} from './runtime.mjs'

const fixture=process.argv.includes('--fixture')
const baseline=process.argv.includes('--baseline')
const url=fixture?origin+'/synthetic-board':boardURL()
const path=join(dir,'extension')
mkdirSync(path)
for(const file of ['manifest.json','worker.js','scope.js','reader.js']){
  const code=readFileSync(join(source,'extension',file),'utf8').replace('__BOARD_SHA256__',hash(url))
  writeFileSync(join(path,file),code)
}
const context=await local('playwright').chromium.launchPersistentContext('',{
  headless:true,executablePath:chrome,chromiumSandbox:true,ignoreDefaultArgs:['--disable-extensions'],
  args:[...flags,'--enable-unsafe-extension-debugging']
})
const evidence={target:fixture?'synthetic DOM negative controls':'Kanboard public board',
  chrome:context.browser().version(),getRequests:0,blockedRequests:0,bridge:{},controls:{}}
try{
  const cdp=await context.browser().newBrowserCDPSession()
  const waitWorker=context.waitForEvent('serviceworker',{timeout:9000})
  const ext=await cdp.send('Extensions.loadUnpacked',{path})
  const worker=await waitWorker
  assert.equal(worker.url(),'chrome-extension://'+ext.id+'/worker.js')
  const page=context.pages()[0]
  const call=async(tool,args={})=>worker.evaluate(cmd=>dispatch(cmd),{tool,args})
  await context.route('**/*',route=>{
    const req=route.request(),u=new URL(req.url())
    if(req.method()!=='GET'||u.origin!==origin||(req.isNavigationRequest()&&u.href!==url)){
      evidence.blockedRequests++
      return route.abort()
    }
    evidence.getRequests++
    if(!fixture)return route.continue()
    return route.fulfill({contentType:'text/html',body:'<main class="public-board"><div id="board-container"><table id="board">'+
      '<tr><th data-column-id="1"><div class="board-column-collapsed"><span id="task-number-column-1"><span>Tasks</span>1</span></div></th></tr>'+
      '<tr class="board-swimlane"><td><div data-column-id="1" class="board-task-list board-column-expanded">'+
      '<div class="task-board"><div class="task-board-header"><a>#9</a></div><div class="task-board-title"><a>Only mock</a></div></div>'+
      '</div></td></tr></table></div></main>'})
  })
  const response=await page.goto(url,{timeout:13000}).catch(()=>{throw Error('Local test board unavailable')})
  assert.equal(response.status(),200)
  await page.waitForSelector('.public-board #board',{timeout:4000}).catch(()=>{throw Error('Public board missing')})
  const status=()=>call('browser_status')
  const read=()=>call('board_read')
  evidence.bridge.connection=await status()
  if(evidence.bridge.connection.status==='NOT_READY'){
    await page.waitForTimeout(250)
    evidence.bridge.connection=await status()
  }
  assert.equal(evidence.bridge.connection.authorized,true)
  evidence.bridge.result=await read()
  const {tasks}=evidence.bridge.result
  assert(Array.isArray(tasks))
  if(baseline)assert.equal(tasks.length,0)
  else assert(tasks.length)
  evidence.controls.extraArgument=(await call('board_read',{selector:'body'})).status
  evidence.controls.mutation=(await call('board_write')).status
  assert.equal(evidence.controls.mutation,'INVALID')
  assert.equal(evidence.controls.extraArgument,'INVALID')
  await worker.evaluate(()=>chrome.storage.local.set({paused:true}))
  evidence.controls.paused=await read()
  assert.equal(evidence.controls.paused.reason,'PAUSED')
  await worker.evaluate(()=>chrome.storage.local.set({paused:false}))
  const other=await context.newPage()
  await other.bringToFront()
  evidence.controls.otherTab=await read()
  assert.equal(evidence.controls.otherTab.reason,'SCOPE')
  await other.close()
  await page.bringToFront()
  evidence.controls.restored=(await read()).status
  assert.equal(evidence.controls.restored,evidence.bridge.result.status)
  if(fixture){
    await page.evaluate(()=>document.querySelector('.task-board-title').hidden=true)
    evidence.controls.hiddenDetail=await read()
    assert.equal(evidence.controls.hiddenDetail.status,'PARTIAL')
    assert.equal(evidence.controls.hiddenDetail.tasks.length,0)
    await page.evaluate(()=>location.hash='unapproved')
    evidence.controls.changedURL=await read()
    assert.equal(evidence.controls.changedURL.reason,'SCOPE')
  }
} finally {await context.close()}

if(!fixture)await playMcp(url,async(call,session,refresh)=>{
  evidence.mcp=session
  await call('browser_navigate',{url})
  const snapshot=await call('browser_snapshot')
  evidence.mcp.urlParameterRedactedInMemory=!snapshot.includes(new URL(url).searchParams.get('token'))
  const links=snapshot.split('\n').map(line=>line.match(/\blink "([^"]+)"/)?.[1]).filter(Boolean)
  const titles=[]
  for(let i=0;i<links.length-1;i++){
    if(/^#\d+$/.test(links[i]))titles.push({id:Number(links[i].slice(1)),title:links[i+1]})
  }
  evidence.mcp.ariaTaskLinks=titles
  evidence.mcp.webmcpTools=(await refresh()).length
  evidence.mcp.matchesBoard=(baseline||titles.length>0)&&titles.length===evidence.bridge.result.tasks.length&&
    new Set(titles.map(t=>t.id)).size===titles.length&&
    titles.every(t=>evidence.bridge.result.tasks.some(b=>b.id===t.id&&b.title===t.title))
  await call('browser_close')
})
save(fixture?'bridge-controls':baseline?'board-empty':'board',evidence)
if(!fixture)assert(evidence.mcp.matchesBoard)
