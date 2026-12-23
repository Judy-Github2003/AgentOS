// Run through the test-only Windows desktop launcher. No user input or model requests.
const {spawn} = require("node:child_process"), fs=require("node:fs"), path=require("node:path")
const assert=require("node:assert/strict"),{performance}=require("node:perf_hooks")
assert.match(process.env.AGENTOS_TEST_DESKTOP||"",/^AgentOS-Test-[a-f0-9]{32}$/)
const [dir,out]=process.argv.slice(2)
fs.mkdirSync(out,{recursive:false})
const exe=path.join(dir,"python","python.exe")
const bootstrap="import sys,runpy;sys.path.insert(0,sys.argv.pop(1));import desktop_guard;sys.argv[0]='live_host';runpy.run_module('live_host',run_name='__main__')"
const t=performance.now()
const p=spawn(exe,["-I","-B","-X","utf8","-c",bootstrap,__dirname,"panel"],{cwd:dir,windowsHide:true,env:{...process.env,AGENTOS_LIVE_HOME:out,TEMP:out,TMP:out,APPDATA:out,LOCALAPPDATA:out},stdio:['pipe','pipe','pipe']})
p.stderr.on("data",s=>fs.appendFileSync(path.join(out,"engine.log"),s))
let ready=false
require("node:readline").createInterface({input:p.stdout}).on("line",line=>{
 if(!line.startsWith("AOS "))return
 const state=JSON.parse(line.slice(4))
 console.log(JSON.stringify({state,elapsed:performance.now()-t}))
 assert.equal(state.live,false)
 if(state.ready&&!ready){
  ready=true
  for(const [n,c] of ["settings","stop","panel","exit"].entries())setTimeout(()=>{if(p.exitCode===null)p.stdin.write(c+"\n")},700*(n+1))
 }
})
const timeout=setTimeout(()=>p.kill(),24000)
p.on("exit",code=>{
 clearTimeout(timeout)
 console.log(JSON.stringify({ready,code,osDesktop:"isolated",shutdown:code===0}))
 assert(ready && code===0)
})
