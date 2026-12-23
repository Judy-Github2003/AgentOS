// On-demand read of the synthetic board. No page data or public URL leaves this process.
import {join,dirname,resolve} from 'node:path'
import {mkdirSync,readFileSync,writeFileSync,unlinkSync,rmdirSync} from 'node:fs'

const report={status:'UNAVAILABLE',authorized:false,reader:'',worker:'',extension:'',mcp:false,expected:0,observed:0}
const project='AgentOS Synthetic Queue'
const files=['manifest.json','scope.js','worker.js','reader.js']
const version=value=>typeof value==='string'&&/^\d+\.\d+\.\d+(\.\d+)?$/.test(value)?value:''
const count=value=>Number.isSafeInteger(value)&&value>=0

async function bridge(rt,url){
  const path=join(rt.dir,'extension')
  mkdirSync(path)
  for(const file of files){
    const code=readFileSync(join(rt.source,'extension',file),'utf8').replace('__BOARD_SHA256__',rt.hash(url))
    writeFileSync(join(path,file),code,{flag:'wx'})
  }
  const context=await rt.local('playwright').chromium.launchPersistentContext('',{
    headless:true,chromiumSandbox:true,executablePath:rt.chrome,timeout:10000,
    ignoreDefaultArgs:['--disable-extensions'],args:[...rt.flags,'--enable-unsafe-extension-debugging']
  })
  try{
    report.chrome=version(context.browser().version())
    const cdp=await context.browser().newBrowserCDPSession()
    const [ext,worker]=await Promise.all([
      cdp.send('Extensions.loadUnpacked',{path}),context.waitForEvent('serviceworker',{timeout:5000})
    ])
    if(worker.url()!=='chrome-extension://'+ext.id+'/worker.js')return
    const page=context.pages()[0]
    await context.route('**/*',route=>{
      const req=route.request(),u=new URL(req.url())
      const allowed=req.isNavigationRequest()?u.href===url:
        u.origin===rt.origin&&(u.pathname.startsWith('/assets/')||u.pathname==='/favicon.ico')
      return req.method()==='GET'&&allowed?route.continue():route.abort()
    })
    const response=await page.goto(url,{timeout:8000})
    if(response?.status()!==200||page.url()!==url||!(await page.title()).includes(project))return
    const call=tool=>worker.evaluate(tool=>dispatch({tool,args:{}}),tool)
    let status=await call('browser_status')
    if(status?.status==='NOT_READY'){
      await page.waitForTimeout(250)
      status=await call('browser_status')
    }
    if(status?.authorized!==true||status.page!=='PUBLIC_BOARD')return
    const result=await call('board_read')
    if(result?.authorized!==true||!['OK','PARTIAL'].includes(result.status))return
    for(const key of ['reader','worker','extension']){
      if(status[key]!==result[key]||!version(result[key]))return
      report[key]=version(result[key])
    }
    report.authorized=true
    report.status='PARTIAL'
    if(!Array.isArray(result.columns)||!Array.isArray(result.tasks))return
    report.observed=result.tasks.length
    if(!result.columns.length||result.columns.some(c=>!count(c.expected)||!count(c.observed)))return
    const expected=result.columns.reduce((n,c)=>n+c.expected,0)
    if(!count(expected))return
    report.expected=expected
    return result
  } finally {await context.close()}
}

async function check(rt){
  const url=rt.boardURL()
  const result=await bridge(rt,url)
  if(!report.authorized)return
  await rt.playMcp(url,async (call,session)=>{
    const server=session?.server?.version
    if(typeof server==='string'&&/^[0-9][a-zA-Z0-9.+-]{1,46}$/.test(server))report.mcpVersion=server
    report.protocol=session.protocol
    let snapshot
    try{
      await call('browser_navigate',{url})
      snapshot=await call('browser_snapshot')
    } finally {await call('browser_close')}
    if(!snapshot.includes(project))return
    report.mcp=true
    if(!result||result.status!=='OK'||report.expected!==report.observed)return
    const links=snapshot.split('\n').map(line=>line.match(/\blink "([^"]+)"/)?.[1]).filter(Boolean)
    const rows=new Map()
    for(let i=0;i<links.length;i++){
      if(!/^#\d+$/.test(links[i]))continue
      const id=Number(links[i].slice(1))
      if(rows.has(id)||!links[i+1])return
      rows.set(id,links[++i])
    }
    if(rows.size!==report.expected||!result.tasks.every(t=>rows.get(t.id)===t.title))return
    report.status='OK'
  })
}

// Only remove individually named scratch files in this invocation's UUID folder.
function finish(rt){
  const root=resolve(rt.stage,'tmp')
  if(dirname(rt.dir)!==root||rt.dir!==join(root,rt.run)||!/^[0-9a-f-]{36}$/.test(rt.run))return
  for(const file of [...files.map(f=>join('extension',f)),'playwright.json']){
    try{unlinkSync(join(rt.dir,file))}catch{}
  }
  for(const path of [join(rt.dir,'extension'),rt.dir]){
    try{rmdirSync(path)}catch{}
  }
}

let rt
try{
  delete process.env.DEBUG
  delete process.env.PWDEBUG
  rt=await import('./runtime.mjs')
  await check(rt)
}catch{
  report.status=report.authorized?'PARTIAL':'UNAVAILABLE'
}finally{
  if(rt)finish(rt)
  process.stdout.write(JSON.stringify(report)+'\n')
}
