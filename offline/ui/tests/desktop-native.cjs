// Run from offline/ui. React + real compiled worker, with a JS bridge in place of WebView2 transport.
const fs=require("node:fs"),path=require("node:path"),assert=require("node:assert/strict");
const {spawn,spawnSync}=require("node:child_process");
const {JSDOM}=require("../node_modules/.tc-check/node_modules/jsdom");
const [studio,fixture,dir]=process.argv.slice(2).map(p=>path.resolve(p));
fs.mkdirSync(dir);
const common={cwd:dir,windowsHide:true,env:{...process.env,LOCALAPPDATA:dir}};
const app=spawn(fixture,[],{...common,stdio:"ignore"});
const dom=new JSDOM(fs.readFileSync("dist/index.html","utf8"),{url:"http://tauri.localhost",runScripts:"outside-only",pretendToBeVisual:true});
const w=dom.window,d=w.document;
const wait=ms=>new Promise(r=>setTimeout(r,ms));
const history=[];
w.scrollTo=()=>{};
w.__TAURI_INTERNALS__={invoke:async (cmd,{action,args}={})=>{
 if(cmd==="control")return "{}";
 assert.equal(cmd,"desktop_center");
 const p=spawnSync(studio,["--desktop-worker"],{...common,input:JSON.stringify({action,args}),timeout:16000,encoding:"utf8"});
 assert.equal(p.status,0);
 const {ok,error}=JSON.parse(p.stdout);if(error)throw error;
 history.push(action);
 if(action==="list"){
   const handle=Number(fs.readFileSync(path.join(dir,"hwnd.txt"),"ascii"));
   const only=ok.windows.filter(t=>t.id===handle&&t.app===path.basename(fixture)&&t.title==="AgentOS Desktop 034 Fixture");
   assert.equal(only.length,1);
   return {windows:only};
 }
 return ok;
}};
async function see(fn){
 for(let i=0;i<80;i++){const result=fn();if(result)return result;await wait(50)}
 throw Error("UI condition not met after "+history.join(" -> "));
}
async function click(text){
 const b=await see(()=>[...d.querySelectorAll("button")].find(n=>!n.disabled&&(n.textContent===text||n.querySelector("strong")?.textContent===text)));
 b.click();await wait(95);
}
(async()=>{
 await see(()=>fs.existsSync(path.join(dir,"hwnd.txt")));
 w.eval(fs.readFileSync("dist/studio.js","utf8"));
 await click("桌面助手");
 const el=await see(()=>d.querySelector(".da-pick select:not(:disabled)"));
 el.value=el.options[1].value;el.dispatchEvent(new w.Event("change",{bubbles:true}));
 await click("连接窗口");await click("Alpha");await click("指给我看");
 await see(()=>d.body.textContent.includes("已标记"));
 await click("勾选「Alpha」");await see(()=>d.body.textContent.includes("控件变化已核验"));
 await click("停止并断开");
 assert.equal(fs.readFileSync(path.join(dir,"ledger.txt"),"utf8").trim(),"Alpha:True");
 assert.equal(history.filter(a=>a==="run").length,1);assert.ok(history.includes("stop"));
 console.log(JSON.stringify({result:"PASS",renderer:"jsdom",worker:"compiled Studio",history,ledger:["Alpha:True"]}));
})().catch(e=>{console.error(e);process.exitCode=1}).finally(()=>{app.kill();dom.window.close()});