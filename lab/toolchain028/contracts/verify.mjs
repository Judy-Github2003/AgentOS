import assert from 'node:assert/strict'
import {spawn,spawnSync} from 'node:child_process'
import {createHash} from 'node:crypto'
import {once} from 'node:events'
import fs from 'node:fs'
import net from 'node:net'
import path from 'node:path'
import {setTimeout as pause} from 'node:timers/promises'

const src=import.meta.dirname
const root=path.join(process.env.LOCALAPPDATA,'AgentOS-Discovery-Lab','integration-028','contracts')
const work=fs.mkdtempSync(path.join(root,'tmp','proof-'))
const gateway=process.argv.includes('--gateway')
const read=file=>fs.readFileSync(file,'utf8').replace(/^\uFEFF/,'')
const json=file=>JSON.parse(read(file))
const save=(file,v)=>fs.writeFileSync(file,JSON.stringify(v,null,2)+'\n')
const hash=file=>createHash('sha256').update(fs.readFileSync(file)).digest('hex')
const api=path.join(src,'openapi.json')
const hurlFile=path.join(src,'preview.hurl')
const spec=json(api)
const evidence={time:new Date().toISOString(),openapiSha256:hash(api),hurlSha256:hash(hurlFile)}
const tools={}
const bin=name=>path.join(root,'bin',name+'.exe')
function call(exe,args,code=0,timeout=60000) {
  const r=spawnSync(exe,args,{cwd:work,encoding:'utf8',windowsHide:true,timeout})
  if (r.error) throw r.error
  if (r.status!==code) throw Error(path.basename(exe)+' exit '+r.status+' '+(r.stderr+r.stdout).slice(0,1500))
  return r.stdout.trim()
}
function npmTool(name,pkg) {
  const dir=path.join(root,'node_modules',pkg)
  const meta=json(path.join(dir,'package.json'))
  const entry=path.resolve(dir,typeof meta.bin==='string'?meta.bin:meta.bin[name])
  const version=call(process.execPath,[entry,'--version'])
  assert(version.includes(meta.version),name+' '+version)
  tools[name]={version:meta.version,path:path.join(root,'node_modules','.bin',name+'.cmd'),entry}
  return entry
}
function nativeTool(name) {
  const exe=bin(name)
  const version=call(exe,['--version']).match(/\b\d+\.\d+\.\d+/)[0]
  tools[name]={version,path:exe}
  return exe
}
function ok(name,text) {
  tools[name].status='verified'
  tools[name].evidence=text
  console.log(name,text)
}
const hurl=nativeTool('hurl')
const diff=nativeTool('oasdiff')
const options=['breaking','--allow-external-refs=false','--fail-on','ERR','--format','json',api]
const change=structuredClone(spec)
change.components.schemas.PreviewRequest.required.push('approver')
change.components.schemas.PreviewRequest.properties.approver={type:'string'}
save(path.join(work,'breaking.json'),change)
const clean=JSON.parse(call(diff,[...options,api]))
const breaking=JSON.parse(call(diff,[...options,'breaking.json'],1))
assert.deepEqual(clean,[])
assert(breaking.some(x=>x.id==='new-required-request-property' && x.text.includes('approver')))
evidence.oasdiff={clean,breaking}
ok('oasdiff','相同合约无差异，新增必填 approver 被识别为破坏性变更。')

const lint=npmTool('spectral','@stoplight/spectral-cli')
const spectral=[lint,'lint','--quiet','--ruleset',path.join(src,'.spectral.yaml'),'--format','json','--fail-severity','warn']
const invalid=structuredClone(spec)
delete invalid.paths['/preview'].post.operationId
save(path.join(work,'bad.json'),invalid)
const findings=JSON.parse(call(process.execPath,[...spectral,api]))
const bad=JSON.parse(call(process.execPath,[...spectral,'bad.json'],1))
assert.deepEqual(findings,[])
assert(bad.some(x=>x.code==='operation-operationId'))
evidence.spectral={findings,negative:bad.map(({code,path,message})=>({code,path,message}))}
ok('spectral','合约无告警，反例缺少 operationId 被识别。')

const quick=npmTool('quicktype','quicktype')
const example=spec.paths['/preview'].post.responses['200'].content['application/json'].example
save(path.join(work,'example.json'),example)
call(process.execPath,[quick,'--lang','rust','--top-level','PreviewResponse','--out','quick.rs','example.json'])
const generated=read(path.join(work,'quick.rs'))
assert(generated.includes('struct PreviewResponse') && /will_write: bool/.test(generated))
evidence.quicktype={from:'OpenAPI 200 synthetic example',sha256:hash(path.join(work,'quick.rs')),rust:generated}
ok('quicktype','从合成的 200 回执生成 Rust 结构体，核对 will_write 为 bool。')

const prism=npmTool('prism','@stoplight/prism-cli')
function testHurl(port) {
  const raw=JSON.parse(call(hurl,['--json','--no-proxy','127.0.0.1','--retry','0','--variable','port='+port,hurlFile]))
  const result=raw.entries.map(entry=>{
    assert.equal(entry.calls.length,1)
    const [{request,response}]=entry.calls
    assert.equal(request.url,'http://127.0.0.1:'+port+'/preview')
    assert.equal(request.method,'POST')
    assert(entry.asserts.length && entry.asserts.every(a=>a.success))
    return {url:request.url,method:request.method,status:response.status,assertions:entry.asserts}
  })
  assert.deepEqual(result.map(x=>x.status),[200,422])
  if (compile) {
    const exe=path.join(root,'target','debug','preview-sdk.exe')
    const reply=JSON.parse(call(exe,[String(port)]))
    assert.deepEqual(reply,example)
    evidence[port===18286?'rustSdkGateway':'rustSdkPrism']=reply
  }
  return result
}
async function mock() {
  const temp=net.createServer()
  temp.listen(0,'127.0.0.1')
  await once(temp,'listening')
  const {port}=temp.address()
  await new Promise(resolve=>temp.close(resolve))
  assert.notEqual(port,18286)
  const child=spawn(process.execPath,[prism,'mock','-h','127.0.0.1','-p',String(port),api],{cwd:work,windowsHide:true,stdio:['ignore','pipe','pipe']})
  let log=''
  child.stdout.on('data',b=>log+=String(b))
  child.stderr.on('data',b=>log+=String(b))
  try {
    for(let i=0;i<300 && child.exitCode===null;i++) {
      if(log.includes('listening') && log.includes('127.0.0.1:'+port)) return testHurl(port)
      await pause(100)
    }
    throw Error('Prism failed to listen: '+log.slice(-1300))
  } finally {
    if(child.exitCode===null) {
      const closed=once(child,'close')
      child.kill()
      await closed
    }
    fs.writeFileSync(path.join(work,'prism.log'),log)
  }
}
const progenitor=bin('cargo-progenitor')
const version=read(path.join(root,'.crates.toml')).match(/cargo-progenitor (\d+\.\d+\.\d+)/)?.[1]
assert(version && fs.existsSync(progenitor),'Run install.ps1 before checking Progenitor')
tools.progenitor={version,path:progenitor}
call(progenitor,['progenitor','--help'])
const output=call(progenitor,['progenitor','-i',api,'-o','sdk','-n','preview-sdk','-v','0.2.8','--include-client','false'])
const lib=path.join(work,'sdk','src','lib.rs')
const client=read(lib)
assert(/async fn preview_task/.test(client) && client.includes('/preview'))
evidence.progenitor={typeSpace:output,clientSha256:hash(lib),manifest:read(path.join(work,'sdk','Cargo.toml'))}
ok('progenitor','从 OpenAPI 生成 Rust 客户端，核对 preview_task 和接口路径。')

const compile=process.argv.includes('--compile')
if (compile) {
  const sdk=path.join(work,'sdk')
  const sources=path.join(sdk,'src')
  save(path.join(sources,'request.json'),spec.paths['/preview'].post.requestBody.content['application/json'].example)
  fs.copyFileSync(path.join(src,'smoke.rs'),path.join(sources,'main.rs'))
  for (const name of ['example.json','quick.rs']) fs.copyFileSync(path.join(work,name),path.join(sources,name))
  const manifest=path.join(sdk,'Cargo.toml')
  let toml=read(manifest)
  if (!/^tokio\s*=/m.test(toml)) toml+='\n[dependencies.tokio]\nversion = "1"\nfeatures = ["rt","time","net"]\n'
  if (!/^serde_json\s*=/m.test(toml)) toml+='\n[dependencies.serde_json]\nversion = "1"\n'
  fs.writeFileSync(manifest,toml)
  const registry=path.join(root,'cargo','registry','src')
  const lock=fs.readdirSync(registry).map(dir=>path.join(registry,dir,'cargo-progenitor-'+version,'Cargo.lock')).find(f=>fs.existsSync(f))
  assert(lock,'Expected the isolated generator Cargo.lock')
  fs.copyFileSync(lock,path.join(sdk,'Cargo.lock'))
  call('cargo.exe',['build','--offline','--quiet','--manifest-path',manifest],0,300000)
  evidence.progenitor.smokeSha256=hash(path.join(src,'smoke.rs'))
}
evidence.prismMock=await mock()
ok('prism','回环地址模拟预览，Hurl 断言 200 与 422。验证结束已关闭本次模拟进程。')
if (gateway) {
  evidence.rustGateway=testHurl(18286)
  const alternate={operationId:'contract-028-alt',title:'Synthetic alternate title'}
  const response=await fetch('http://127.0.0.1:18286/preview',{
    method:'POST',redirect:'error',headers:{'Content-Type':'application/json'},
    signal:AbortSignal.timeout(10000),body:JSON.stringify(alternate)
  })
  assert.equal(response.status,200)
  evidence.gatewayEcho=await response.json()
  assert.deepEqual(evidence.gatewayEcho,{...example,...alternate})
}
if (compile) {
  const target=gateway?'Prism 和 Rust 预览网关':'Prism 模拟服务'
  tools.progenitor.evidence+=' 已编译并调用'+target+'。'
  tools.quicktype.evidence+=' 已编译并解析'+target+'的预览回执。'
}
ok('hurl',gateway?'Prism 和本地 Rust 预览网关各通过 200、422 断言。':'Prism 模拟通过 200、422 断言。')

save(path.join(src,gateway?'evidence-gateway.json':'evidence.json'),evidence)
save(path.join(src,gateway?'tools-gateway.json':'tools.json'),tools)
