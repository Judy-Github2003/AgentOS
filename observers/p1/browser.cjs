// Dedicated Windows browser client for the isolated Odoo order. No host or model option.
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const readline = require('node:readline');
const {chromium}=require(require.resolve('playwright-core',{paths:[__dirname,path.join(os.tmpdir(),'p1-blind-playwright-runtime')]}));
const origin='http://127.0.0.1:18189';
const credPath='//wsl.localhost/FedoraLinux-45/home/agentos/.local/share/agentos-discovery-lab/p1-odoo/private/reader.json';
const send=value=>process.stdout.write(JSON.stringify(value)+'\n');
async function main(){
 const browser=await chromium.launch({executablePath:'C:/Program Files/Google/Chrome/Application/chrome.exe',headless:true});
 try {
 const context=await browser.newContext();
 await context.route('**/*',r=>new URL(r.request().url()).origin===origin?r.continue():r.abort());
 const page=await context.newPage();
 const cred=JSON.parse(fs.readFileSync(credPath,'utf8'));
 const login=await context.request.post(origin+'/web/session/authenticate',{data:{jsonrpc:'2.0',method:'call',id:1,params:{db:'agentos_p1',login:cred.login,password:cred.password}}});
 if(!(await login.json()).result?.uid)throw Error('Odoo reader authentication failed');
 // Explicitly owned test UI using the same origin's authenticated business read.
 await page.route(origin+'/agentos-p1-correlation-harness',r=>r.fulfill({contentType:'text/html',body:'<button id="read">Verify P00001</button><output></output>'}));
 await page.goto(origin+'/agentos-p1-correlation-harness');
 await page.evaluate(()=>{document.querySelector('button').onclick=async()=>{
  const op=document.querySelector('button').dataset.operation;
  const r=await fetch('/web/dataset/call_kw/purchase.order/read?agentos_p1='+op,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({jsonrpc:'2.0',method:'call',id:1,params:{model:'purchase.order',method:'read',args:[[1],['name','state','amount_total','amount_untaxed','amount_tax']],kwargs:{}}})});
  const row=(await r.json()).result?.[0]; document.querySelector('output').textContent=JSON.stringify({op,row});
 }});
 const cdp=await context.newCDPSession(page);await cdp.send('Network.enable');
 const target=(await cdp.send('Target.getTargetInfo')).targetInfo;
 const requests=new Map(), responses=new Map();
 cdp.on('Network.requestWillBeSent',e=>{const op=new URL(e.request.url).searchParams.get('agentos_p1');if(op)requests.set(op,{id:e.requestId,t:e.timestamp});});
 cdp.on('Network.responseReceived',e=>{const op=new URL(e.response.url).searchParams.get('agentos_p1');if(op)responses.set(op,{id:e.requestId,t:e.timestamp,status:e.response.status});});
 send({ready:true,context:target.browserContextId,page:target.targetId});
 for await(const line of readline.createInterface({input:process.stdin})){
  const op=line.trim();if(!/^p1c-[a-f0-9]{10}-[0-9]{3}$/.test(op))throw Error('bad operation');
  await page.locator('button').evaluate((e,v)=>e.dataset.operation=v,op);
  const start=process.hrtime.bigint();
  await page.getByRole('button',{name:'Verify P00001'}).click();
  await page.waitForFunction(op=>document.querySelector('output').textContent.includes(op),op);
  const result=JSON.parse(await page.locator('output').innerText());
  const row=result.row;
  const ok=row?.id===1&&row.name==='P00001'&&row.state==='purchase'&&row.amount_total===28.75&&row.amount_untaxed===25&&row.amount_tax===3.75;
  const req=requests.get(op),res=responses.get(op);
  send({op,ok,row,request:req,response:res,start_ns:start.toString(),end_ns:process.hrtime.bigint().toString()});
 }
 } finally {await browser.close();}
}
main().catch(e=>{process.stderr.write(e.name+': '+String(e.message).split('\n')[0]+'\n');process.exitCode=1;});
