'use strict'
const {createInterface}=require('node:readline/promises')
const {spawnSync}=require('node:child_process')
const {join}=require('node:path')
;(async()=>{
  const io=createInterface({input:process.stdin,output:process.stdout})
  try{
    const query=(process.argv[2]||await io.question('输入要查询的 4399 游戏名称，按回车查询\n> ')).trim()
    if(!/^[A-Za-z0-9 一-鿿]{1,24}$/.test(query)){console.error('限 1 至 24 个汉字、英文、数字或空格。');return}
    const bin=join(__dirname,'agentos-4399.exe')
    const messages=[
      {id:1,method:'initialize',params:{protocolVersion:'2025-11-25',capabilities:{},clientInfo:{name:'local-catalog',version:'1'}}},
      {method:'notifications/initialized'},
      {id:2,method:'tools/list'},
      {id:3,method:'tools/call',params:{name:'catalog_lookup',arguments:{query}}}
    ]
    const out=spawnSync(bin,[],{input:messages.map(m=>JSON.stringify({jsonrpc:'2.0',...m})+'\n').join(''),encoding:'utf8',timeout:82000,windowsHide:true})
    if(out.status!==0)throw Error('MCP')
    const r=out.stdout.trim().split('\n').map(s=>JSON.parse(s)).find(m=>m.id===3).result.structuredContent
    if(r.status==='UNAVAILABLE'){console.error('本次查询不可用，请检查网络、Chrome 和 Playwright。',r.reason);return}
    if(r.status==='NO_MATCH'){console.log('站点显示没有结果。');return}
    console.log('站点报告的相关结果',r.siteTotal??'未读取','  本页标题匹配',r.titleMatchesOnPage)
    if(r.status==='VERIFIED')console.log('\n已核对详情页',r.detail.title,r.detail.category,r.detail.date||'',r.detail.h5?'H5':'','\n'+r.detail.url)
    else console.log('\n尚未唯一核对详情。请按下方全名查询，或检查网站结构是否变化。')
    for(const item of r.candidates)console.log('·',item.title.replace(/[\x00-\x1f\x7f-\x9f]/g,' '),item.url)
  }finally{io.close()}
})().catch(()=>{console.error('未收到 MCP 回执，请检查同目录程序与浏览器依赖。');process.exitCode=1})
