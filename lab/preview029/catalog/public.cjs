'use strict'
const {join}=require('node:path')
const {existsSync}=require('node:fs')
const {randomUUID}=require('node:crypto')
const home='https://www.4399.com/'
const isDetail=s=>/^https:\/\/www\.4399\.com\/flash\/[0-9]+\.htm$/.test(s)
const compact=s=>s.trim().replace(/\s+/g,' ')
const norms=s=>compact(s).toLowerCase()

async function launch(){
  const dir=join(process.env.LOCALAPPDATA,'AgentOS-Discovery-Lab','integration-028','browser','fast','node_modules','playwright')
  const pw=existsSync(dir)?require(dir):require('playwright')
  return pw.chromium.launch({executablePath:join(process.env.ProgramFiles,'Google','Chrome','Application','chrome.exe'),
    headless:true,chromiumSandbox:true,args:['--disable-sync','--disable-component-update','--disable-background-networking']})
}

// Only top-level GET forms in a fresh, script-free Chrome context. No account or game actions.
async function catalog(raw){
  const query=compact(raw)
  const result={run:randomUUID(),at:new Date().toISOString(),query,status:'UNAVAILABLE',scope:'public_catalog_first_page',
    pages:[],actions:[],blocked:0}
  if(!/^[a-zA-Z0-9 一-鿿]{1,24}$/.test(query))return {...result,reason:'INVALID_QUERY'}
  let browser,step='launch'
  try {
    browser=await launch()
    result.browser=browser.version()
    const ctx=await browser.newContext({locale:'zh-CN',acceptDownloads:false,javaScriptEnabled:false,serviceWorkers:'block'})
    const page=await ctx.newPage()
    let allow=u=>u.href===home
    await ctx.route('**/*',route=>{
      const req=route.request(),url=new URL(req.url())
      if(req.method()==='GET'&&req.isNavigationRequest()&&req.frame()===page.mainFrame()&&allow(url)&&!url.username&&!url.password)return route.continue()
      result.blocked++
      return route.abort()
    })
    page.setDefaultTimeout(18000)
    async function record(r){
      if(!r||!allow(new URL(page.url())))throw Error('DESTINATION')
      result.pages.push({step,method:r.request().method(),status:r.status(),url:page.url().split('?')[0],
        charset:await page.evaluate(()=>document.characterSet)})
      if(!r.ok())throw Error('HTTP')
    }
    step='home'
    await record(await page.goto(home,{waitUntil:'domcontentloaded'}))
    const form=await page.evaluate(()=>{
      const choices=[...document.forms].map((f,i)=>{
        const inputs=[...f.elements].filter(e=>e.name&&['text','search'].includes(e.type)&&!e.disabled)
        if(f.method!=='get'||inputs.length!==1||![...f.elements].some(e=>e.type==='submit')||[...new FormData(f).keys()].length!==1)return null
        return {index:i,action:f.action,key:inputs[0].name}
      }).filter(Boolean)
      return {choices,linkCount:document.links.length}
    })
    result.homeLinks=form.linkCount
    if(form.choices.length!==1)return {...result,reason:'AMBIGUOUS_SEARCH'}
    const {action,key,index}=form.choices[0]
    const dest=new URL(action)
    if(dest.origin!=='https://so2.4399.com'||dest.search||dest.hash||dest.username||dest.password||!/^[a-zA-Z0-9_]+$/.test(key))
      return {...result,reason:'UNEXPECTED_FORM'}
    result.form={action,key,method:'GET'}
    step='results'
    allow=u=>u.origin===dest.origin&&u.pathname===dest.pathname&&[...u.searchParams.keys()].length===1&&u.searchParams.has(key)
    // Native form serialization preserves the source document's charset, including GBK.
    const [response]=await Promise.all([page.waitForNavigation({waitUntil:'domcontentloaded'}),
      page.evaluate(({index,key,query})=>{
        const f=document.forms[index]
        f.target='_self'
        f.elements.namedItem(key).value=query
        f.requestSubmit()
      },{index,key,query})])
    result.actions.push('form.requestSubmit')
    await record(response)
    const data=await page.evaluate(()=>({
      summary:document.body.innerText.replace(/\s+/g,' ').match(/找到\s*(.{1,55}?)\s*相关游戏\s*(\d+)\s*个/)?.slice(1),
      links:[...document.links].map(a=>[a.innerText.trim().slice(0,70),a.href.split('#')[0]])
    }))
    const matches=new Map()
    for(const [s,url] of data.links)if(isDetail(url)&&norms(s).includes(norms(query)))matches.set(url,compact(s))
    result.siteTotal=data.summary?Number(data.summary[1]):null
    result.queryEcho=!!data.summary&&norms(data.summary[0])===norms(query)
    const hits=Array.from(matches,([url,title])=>({title,url}))
    result.titleMatchesOnPage=hits.length
    result.candidates=hits.slice(0,6)
    const exact=hits.filter(e=>norms(e.title)===norms(query))
    if(!result.queryEcho||exact.length!==1){
      result.status=result.queryEcho&&result.siteTotal===0&&hits.length===0?'NO_MATCH':'PARTIAL'
      result.reason=!result.queryEcho?'UNVERIFIED_QUERY':exact.length?'MULTIPLE_EXACT':'NO_SINGLE_EXACT_ON_PAGE'
      return result
    }
    result.status='PARTIAL'
    step='detail'
    const chosen=exact[0]
    allow=u=>u.href===chosen.url
    await record(await page.goto(chosen.url,{waitUntil:'domcontentloaded'}))
    const detail=await page.evaluate(()=>{
      const text=document.body.innerText.replace(/\s+/g,' ')
      const headings=[...document.querySelectorAll('h1')].map(h=>h.innerText.trim())
      return {title:headings.length===1?headings[0].slice(0,70):null,
        category:text.match(/分类[：:]\s*([^\s|]{1,20})/)?.[1]||null,
        date:text.match(/日期[：:]\s*(\d{4}-\d{2}-\d{2})/)?.[1]||null,
        h5:/H5游戏|Html5游戏/i.test(text.slice(0,620)),
        arrowKeys:/方向键.{0,15}[↑↓←→]/.test(text),
        otherStartLinks:[...document.links].filter(a=>a.innerText.trim()==='开始游戏'&&a.pathname!==location.pathname).length}
    })
    result.detail={url:chosen.url,...detail}
    if(detail.title&&compact(detail.title)===chosen.title&&detail.category&&result.siteTotal>=hits.length){
      result.status='VERIFIED'
    } else result.reason='INCOMPLETE_OR_CONFLICTING_DETAIL'
    return result
  } catch(e){
    result.reason=step.toUpperCase()+(e.name==='TimeoutError'?'_TIMEOUT':'_UNAVAILABLE')
    return result
  } finally {if(browser)await browser.close()}
}
if(require.main===module)catalog(process.argv[2]||'').then(o=>console.log(JSON.stringify(o)))
module.exports={catalog,launch,isDetail}
