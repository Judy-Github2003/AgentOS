'use strict';
// AgentOS 0.5.0: an observed workflow contains data only. No expressions,
// page scripts, CSS, raw HTTP requests, cookies or selectors supplied by an AI.
const fs=require('node:fs'),path=require('node:path'),crypto=require('node:crypto');
const readline=require('node:readline');
const sha=b=>crypto.createHash('sha256').update(b).digest('hex');
const delay=n=>new Promise(r=>setTimeout(r,n));
const object=v=>v!==null&&typeof v==='object'&&!Array.isArray(v);
const label=v=>typeof v==='string'&&v.trim()&&v.length<=512&&!/[\0-\x08]/.test(v);
const field=v=>typeof v==='string'&&/^[A-Za-z][A-Za-z0-9_]{0,63}$/.test(v)&&!['constructor','prototype','toString'].includes(v);
const sensitive=/(?:passw(?:or)?d|secret|api.?key|authorization|csrf|session|cookie|token|credential|bearer|验证码|密码|密钥)/i;
const user=process.env.AGENTOS_WEB_USER||'', password=process.env.AGENTOS_WEB_PASSWORD||'';
delete process.env.AGENTOS_WEB_USER;delete process.env.AGENTOS_WEB_PASSWORD;
class Refusal extends Error{}
function need(v,code){if(!v)throw new Refusal(code)}
const reason=e=>e instanceof Refusal?e.message:'BROWSER_OR_IO_ERROR';
const json=x=>JSON.stringify(x);
function read(file){
 const stat=fs.statSync(file);need(stat.isFile()&&stat.size<8388608,'SIZE');
 return fs.readFileSync(file)
}
const load=file=>JSON.parse(read(file));
const print=x=>process.stdout.write(json(x)+'\n');
function save(file,data){
 const fd=fs.openSync(file,'wx',0o600);
 try{fs.writeFileSync(fd,JSON.stringify(data,null,2)+'\n');fs.fsyncSync(fd)}finally{fs.closeSync(fd)}
}
function clean(s){
 s=String(s);
 if(password)s=s.replaceAll(password,'[credential]');
 if(user&&user.length>=3)s=s.replaceAll(user,'[user]');
 return s.replace(/(?:Bearer\s+|eyJ)[A-Za-z0-9._~+-]{12,}/gi,'[hidden]').replace(/[A-Za-z0-9_-]{36,}/g,'[opaque]').replace(/[A-Za-z0-9._+-]+@[A-Za-z0-9.-]+\.[A-Za-z]+/g,'[email]')
}
function originOf(s){
 const u=new URL(s);
 need(u.origin==='http://127.0.0.1:'+u.port&&Number(u.port)>=1024&&(s===u.origin||s===u.origin+'/'),'LOOPBACK_ROOT');
 return u.origin
}
const sortedKeys=x=>object(x)?Object.keys(x).filter(k=>/^[A-Za-z][A-Za-z0-9_-]{0,63}$/.test(k)&&!sensitive.test(k)).sort().slice(0,48):[];
// Keep method, sanitized route shape and parameter names only. Never record
// request headers, values, full response bodies, or login request field names.
function network(req,status,origin,phase){
 const u=new URL(req.url());if(u.origin!==origin||!['xhr','fetch','document'].includes(req.resourceType()))return null;
 const method=req.method();
 const route=u.pathname.split('/').map(s=>/^\d+$/.test(s)?':n':/^[0-9a-f-]{20,}$/i.test(s)?':id':sensitive.test(s)||s.length>26||s.includes('%')?':hidden':s).join('/');
 const record={method,path:clean(route),status,phase};
 if(phase==='business'&&!/login|auth|register|sign[-_]?in|token|session|reset|password/i.test(u.pathname)){
   record.query=sortedKeys(Object.fromEntries(u.searchParams));
   if(!['GET','HEAD'].includes(method)){
     try{
       const body=req.postDataJSON();record.fields=sortedKeys(body);
       if(object(body)&&!Array.isArray(body)){
         const type=v=>v===null?'null':Array.isArray(v)?'array':Number.isSafeInteger(v)?'integer':typeof v;
         record.types=Object.fromEntries(record.fields.map(k=>[k,type(body[k])]));
       }
     }catch{record.fields=[]}
   }
 }
 return record
}
function bin(){
 const candidates=process.platform==='win32'?['C:/Program Files/Google/Chrome/Application/chrome.exe','C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe','C:/Program Files/Microsoft/Edge/Application/msedge.exe']:['/usr/bin/chromium','/usr/bin/google-chrome'];
 const p=candidates.find(p=>fs.existsSync(p));need(p,'BROWSER_MISSING');return p
}
function find(page,t){
 need(object(t),'TARGET');
 let scope=page;
 if(t.within)scope=find(page,t.within);
 const name=t.name;
 let loc;
 if(t.role)loc=scope.getByRole(t.role,name===undefined?{}:{name,exact:true});
 else if(t.label)loc=scope.getByLabel(t.label,{exact:true});
 else if(t.placeholder)loc=scope.getByPlaceholder(t.placeholder,{exact:true});
 else if(t.text)loc=scope.getByText(t.text,{exact:true});
 else if(t.title)loc=scope.getByTitle(t.title,{exact:true});
 else if(t.type==='password')loc=scope.locator('input[type=password]');
 else if(t.kind==='link')loc=scope.getByRole('link');
 else throw new Refusal('NO_MATCHER');
 if(t.contains)loc=loc.filter({hasText:t.contains});
 return loc.filter({visible:true})
}
function validateTarget(t,depth=0){
 need(object(t)&&depth<4,'INVALID_TARGET');
 const keys=['role','label','placeholder','text','title','type','kind'];
 need(keys.filter(k=>Object.hasOwn(t,k)).length===1,'TARGET_KIND');
 for(const [k,v] of Object.entries(t)){
  if(k==='within'){validateTarget(v,depth+1);continue}
  if(k==='name'&&v===''&&['textbox','spinbutton','searchbox'].includes(t.role))continue;
  need([...keys,'name','contains'].includes(k)&&label(v),'BAD_SELECTOR');
  if(k==='name')need(t.role,'ROLE_REQUIRED');
  if(k==='role')need(/^[a-z]{2,26}$/.test(v),'ROLE');
  if(k==='type')need(v==='password','TYPE');
  if(k==='kind')need(v==='link','KIND')
 }
}
const ops=['home','reload','activate','fill','select','expect','read','press','check'];
function validateStep(s,auth=false){
 need(object(s)&&ops.includes(s.op),'STEP');
 need(Object.keys(s).every(k=>['op','target','value','credential','many','empty','attribute','absent'].includes(k)),'STEP_KEYS');
 if(!['home','reload'].includes(s.op))validateTarget(s.target);
 if(s.credential!==undefined){
  need(auth&&s.op==='fill'&&['user','password'].includes(s.credential)&&s.value===undefined,'CREDENTIAL_SCOPE')
 }else if(auth&&s.op==='fill')throw new Refusal('LOGIN_VALUES_FORBIDDEN');
 if(['fill','select','press'].includes(s.op)&&!s.credential)need(typeof s.value==='string'&&s.value.length<4097,'VALUE');
 if(s.op==='press')need(['Enter','Escape','Tab'].includes(s.value),'KEY');
 if(s.op==='check')need(typeof s.value==='boolean','CHECK');
 if(s.attribute)need(['text','value','checked','name'].includes(s.attribute),'READ_TYPE');
 if(s.target?.type==='password')need(s.credential==='password','PROTECTED_FIELD');
}
async function one(locator,visible=true){
 try{await locator.first().waitFor({state:visible?'visible':'hidden',timeout:4500})}catch{throw new Refusal('NOT_FOUND')}
 const n=await locator.count();need(n===1,n>1?'AMBIGUOUS':'NOT_FOUND');
 return locator
}
async function openBrowser(origin,limits){
 const {chromium}=require('playwright-core');
 const browser=await chromium.launch({executablePath:bin(),headless:true,chromiumSandbox:true,timeout:15000,
   args:['--disable-background-networking','--disable-sync','--no-first-run','--disable-extensions','--no-proxy-server','--disable-quic']});
 try{
 const ctx=await browser.newContext({acceptDownloads:false,serviceWorkers:'block',locale:'en-US',permissions:[]});
 const page=await ctx.newPage();
 const trail=[],blocked=[],denials=[];let phase='login',dispatched=false;
 const remaining=limits?limits.map(x=>({...x})):null;
 ctx.on('page',p=>{if(p!==page)p.close().catch(()=>{})});
 await ctx.routeWebSocket(/.*/,ws=>ws.close().catch(()=>{}));
 await ctx.route('**/*',async route=>{
   const q=route.request();try{
     const u=new URL(q.url());if(u.origin===origin&&!u.username&&!u.password&&q.frame()===page.mainFrame()){
       if(remaining&&!['GET','HEAD','OPTIONS'].includes(q.method())){
          const s=network(q,0,origin,phase);
          const index=remaining.findIndex(x=>x.method===s?.method&&x.path===s?.path&&x.phase===phase&&json(x.fields)===json(s.fields));
          if(index<0){blocked.push('UNOBSERVED_MUTATION');denials.push(s);return await route.abort()}
          remaining.splice(index,1);if(phase==='business')dispatched=true
       }
       return await route.continue()
     }
   }catch{}
   blocked.push('DENIED');await route.abort().catch(()=>{})
 });
 page.on('response',res=>{try{const r=network(res.request(),res.status(),origin,phase);if(r)trail.push(r)}catch{}});
 page.setDefaultTimeout(5000);
 async function settle(){
   await page.waitForLoadState('domcontentloaded',{timeout:5000}).catch(()=>{});
   await delay(450);
   need(new URL(page.url()).origin===origin,'ORIGIN_CHANGED')
 }
 async function view(){
  await settle();
  const tree=await page.locator('body').ariaSnapshot({timeout:4000});
  const hints=await page.locator('input:not([type=hidden]),textarea,[contenteditable=true],select').evaluateAll(els=>els.filter(e=>e.getClientRects().length).slice(0,30).map(e=>({type:e.type||e.tagName.toLowerCase(),placeholder:e.placeholder,aria:e.getAttribute('aria-label'),labels:Array.from(e.labels||[],l=>l.innerText.slice(0,140))})));
  return {title:clean(await page.title()),tree:clean(tree.replace(/^.*?\/url:.*$/gm,'').slice(0,18000)),hints:JSON.parse(clean(json(hints))),blocked:blocked.length}
 }
 async function run(s,auth=false){
   validateStep(s,auth);phase=auth?'login':'business';
   if(s.op==='home'){await page.goto(origin+'/',{waitUntil:'domcontentloaded'});await settle();return}
   if(s.op==='reload'){await page.reload({waitUntil:'domcontentloaded'});await settle();return}
   need(new URL(page.url()).origin===origin,'ORIGIN_CHANGED');
   const l=find(page,s.target);
   if(s.op==='read'&&s.many){
     if(!s.empty)await l.first().waitFor({state:'visible',timeout:5000});
     const n=await l.count();need(n<=100,'RESULT_TOO_LARGE');
     const list=[];for(let i=0;i<n;i++)list.push(await readControl(l.nth(i),s.attribute));
     return {count:n,items:list}
   }
   if(s.op==='expect'&&s.absent){await delay(350);need(await l.count()===0,'EXISTS');return {absent:true}}
   await one(l);
   if(s.op==='read')return await readControl(l,s.attribute);
   if(s.op==='expect')return {matched:true};
   need(await l.isEnabled(),'DISABLED');
   if(s.op==='fill'){
     const prot=await l.evaluate(e=>e.type==='password'||e.autocomplete==='current-password'||e.autocomplete==='new-password');
     need(prot===(s.credential==='password'),'PROTECTED_FIELD');
     const v=s.credential?(s.credential==='user'?user:password):s.value;
     if(s.credential)need(v,'LOGIN_ENV_REQUIRED');
     await l.fill(v)
   }else if(s.op==='select')await l.selectOption({label:s.value});
   else if(s.op==='check')await l.setChecked(s.value);
   else if(s.op==='press')await l.press(s.value);
   else {
     const ok=await l.evaluate((e,origin)=>{
       if(e.tagName==='A'&&e.href&&new URL(e.href).origin!==origin)return false;
       if(e.form&&new URL(e.form.action).origin!==origin)return false;
       if(e.disabled||e.getAttribute('aria-disabled')==='true')return false;
       if(typeof e.click!=='function')return false;e.click();return true
     },origin);need(ok,'ACTIVATION_BLOCKED')
   }
   await settle()
 }
 async function readControl(l,attr){
   need(!(await l.evaluate(e=>e.type==='password'||['password','username','current-password','new-password'].includes(e.autocomplete))),'PROTECTED_FIELD');
   if(attr==='checked')return l.isChecked();
   const text=attr==='value'?await l.inputValue():attr==='name'?await l.getAttribute('aria-label'):await l.innerText();
   return clean((text||'').trim().slice(0,2000))
 }
 async function settleLogin(){await page.waitForLoadState('networkidle',{timeout:8000});await delay(600)}
 return {run,view,settleLogin,trail,blocked,denials,get dispatched(){return dispatched},close:()=>browser.close()}
 }catch(e){await browser.close();throw e}
}
async function observe(origin,out){
 need(!fs.existsSync(out),'NEW_TRACE_REQUIRED');
 const c=await openBrowser(origin);
 const trace={schema:'agentos.observation.v1',origin,actions:[]};
 try{
  const lines=readline.createInterface({input:process.stdin,crlfDelay:Infinity});
  for await(const line of lines){
   let rec;
   try{
    const command=JSON.parse(line);
    if(command.op==='finish')break;
    if(command.op==='view'){print({ok:true,view:await c.view()});continue}
    const auth=command.phase==='login';delete command.phase;
    const start=c.trail.length;
    rec={index:trace.actions.length,phase:auth?'login':'business',step:command};
    const output=await c.run(command,auth);
    const view=await c.view();
    rec.ok=true;rec.network=c.trail.slice(start);rec.pageHash=sha(view.tree);
    trace.actions.push(rec);print({ok:true,index:rec.index,output,network:rec.network,view})
   }catch(e){
    if(rec)trace.actions.push({index:rec.index,ok:false,error:reason(e)});
    print({ok:false,error:reason(e),index:rec?.index})
   }
  }
  await c.close();save(out,trace);print({ok:true,closed:true,steps:trace.actions.length})
 }finally{await c.close().catch(()=>{})}
}
const mut=r=>!['GET','HEAD','OPTIONS'].includes(r.method);
const okStatus=n=>Number.isInteger(n)&&n>=200&&n<400;
const slot=/^\{\{([A-Za-z][A-Za-z0-9_]{0,63})\}\}$/;
function rewrite(value,fn,key=''){
 if(typeof value==='string')return fn(value,key);
 if(Array.isArray(value))return value.map(v=>rewrite(v,fn,key));
 if(!object(value))return value;
 return Object.fromEntries(Object.entries(value).map(([k,v])=>[k,rewrite(v,fn,k)]))
}
function compile(trace,recipe,evidence){
 need(trace.schema==='agentos.observation.v1'&&Array.isArray(trace.actions)&&Array.isArray(recipe.tools),'TRACE');
 const pack={schema:'agentos.observed.v1',title:recipe.title,version:'0.5.0',origin:originOf(trace.origin),evidence_sha256:evidence};
 function pick(indices,phase){
  need(Array.isArray(indices)&&indices.length>0&&indices.length<=80,'INDEXES');
  return indices.map(i=>{
    const a=trace.actions[i];
    need(Number.isInteger(i)&&a?.ok&&a.index===i&&a.phase===phase&&Array.isArray(a.network),'UNOBSERVED_STEP');
    validateStep(a.step,phase==='login');
    return a
  })
 }
 function changes(actions){
  return actions.flatMap((a,step)=>a.network.filter(mut).map(r=>{
    need(okStatus(r.status)&&r.phase===a.phase,'FAILED_OBSERVATION');
    const {method,path,phase,fields}=r;
    return {method,path,phase,step,...(fields?{fields}:{})}
  }))
 }
 const auth=pick(recipe.login,'login');
 pack.login=auth.map(a=>a.step);pack.loginEffects=changes(auth);
 pack.tools=recipe.tools.map(t=>{
   const actions=pick(t.indices,'business');
   const effects=changes(actions),write=effects.length>0;
   need(t.write===write,'WRITE_CLASSIFICATION');
   const examples=new Map(),properties={},used=new Set();
   for(const [k,b] of Object.entries(t.bindings)){
     need(field(k)&&!sensitive.test(k)&&label(b.description)&&Array.isArray(b.examples)&&b.examples.length>=1,'BINDING');
     for(const value of b.examples){need(label(value)&&!examples.has(value),'OVERLAPPING_INPUTS');examples.set(value,k)}
     const prop=properties[k]={type:'string',description:b.description,minLength:1,maxLength:255};
     if(b.quantity===true)prop.pattern='^[1-9][0-9]{0,5}$';
   }
   const required=Object.keys(properties);
   const steps=actions.map(a=>rewrite(a.step,(v,key)=>{
     need(!slot.test(v),'RESERVED_VALUE');
     if(!['value','text','label','placeholder','name','contains','title'].includes(key)||!examples.has(v))return v;
     const id=examples.get(v);used.add(id);return '{{'+id+'}}'
   }));
   need(used.size===required.length,'UNUSED_BINDING');
   if(write){
     properties._operation={type:'string',description:'业务操作号，同号最多提交一次。',maxLength:64};
     properties._execute={type:'boolean',default:false,description:'默认仅预览。确认影响后设为 true。'};
     required.push('_operation')
   }
   return {name:t.name,description:t.description,write,steps,effects,sourceSteps:t.indices,
     readChecks:t.readChecks||{},inputSchema:{type:'object',properties,required,additionalProperties:false}}
 });
 validate(pack);return pack
}
function validate(p){
 need(p.schema==='agentos.observed.v1'&&p.version==='0.5.0'&&label(p.title)&&/^[a-f0-9]{64}$/.test(p.evidence_sha256),'BAD_PACK');
 need(originOf(p.origin)===p.origin,'ORIGIN');
 need(Array.isArray(p.login)&&p.login.length<=20&&p.login[0]?.op==='home','LOGIN');
 p.login.forEach(s=>validateStep(s,true));
 need(['user','password'].every(k=>p.login.filter(s=>s.credential===k).length===1),'LOGIN_SLOTS');
 need(!json(p.login).includes('{{'),'DYNAMIC_LOGIN');
 function validateEffects(list,steps,phase){
  need(Array.isArray(list)&&list.length<=20,'EFFECTS');
  for(const e of list){
   need(['POST','PUT','PATCH'].includes(e.method)&&label(e.path)&&e.path.startsWith('/')&&e.phase===phase&&Number.isInteger(e.step)&&steps[e.step],'EFFECT');
   need(!/register|sign[-_]?up|reset[-_]?password/i.test(e.path),'ACCOUNT_CREATION_NOT_REPLAYABLE');
   if(e.fields)need(Array.isArray(e.fields)&&e.fields.every(f=>!sensitive.test(f)&&label(f)),'BAD_FIELDS')
  }
 }
 validateEffects(p.loginEffects,p.login,'login');
 need(Array.isArray(p.tools)&&p.tools.length&&p.tools.length<=64,'TOOL_COUNT');
 const names=new Set();
 for(const t of p.tools){
  need(typeof t.name==='string'&&/^[A-Za-z][A-Za-z0-9_.-]{0,63}$/.test(t.name)&&!names.has(t.name)&&label(t.description),'TOOL_NAME');names.add(t.name);
  need(Array.isArray(t.steps)&&t.steps.length>0&&t.steps.length<=80,'TOOL_STEPS');
  validateEffects(t.effects,t.steps,'business');
  need(t.write===(t.effects.length>0),'WRITE_MISMATCH');
  const s=t.inputSchema;need(s?.type==='object'&&object(s.properties)&&Array.isArray(s.required)&&s.additionalProperties===false,'SCHEMA');
  if(t.write){
   need(s.properties._operation?.type==='string'&&s.required.includes('_operation')&&s.properties._execute?.type==='boolean'&&s.properties._execute.default===false,'WRITE_CONTRACT');
   need(t.steps.slice(t.effects.at(-1).step+1).some(s=>s.op==='read'||s.op==='expect'),'READBACK_REQUIRED')
  }
  for(const [k,prop] of Object.entries(s.properties)){
   if(t.write&&['_operation','_execute'].includes(k))continue;
   need(field(k)&&!sensitive.test(k)&&prop?.type==='string'&&s.required.includes(k)&&(!prop.pattern||prop.pattern==='^[1-9][0-9]{0,5}$'),'PARAMETER')
  }
  for(const step of t.steps){
   validateStep(step);
   rewrite(step,(v,k)=>{
    const match=v.match(slot);
    if(match)need(['value','text','label','placeholder','name','contains','title'].includes(k)&&Object.hasOwn(s.properties,match[1]),'UNKNOWN_SLOT');
    return v
   })
  }
  for(const [k,v] of Object.entries(t.readChecks||{}))need(t.steps[k]?.op==='read'&&field(v)&&Object.hasOwn(s.properties,v),'READ_CHECK')
 }
}
function prepare(t,a){
 const {properties,required}=t.inputSchema;
 need(object(a)&&required.every(k=>Object.hasOwn(a,k)),'MISSING_PARAMETER');
 for(const [k,v] of Object.entries(a)){
   need(Object.hasOwn(properties,k),'UNEXPECTED_PARAMETER');
   if(k==='_execute'){need(typeof v==='boolean','EXECUTE_TYPE');continue}
   if(k==='_operation'){need(typeof v==='string'&&/^[a-zA-Z0-9][a-zA-Z0-9._-]{0,63}$/.test(v),'OPERATION_ID');continue}
   need(label(v)&&v.length<=255&&v.trim()===v&&!/[\r\n\t]/.test(v)&&!slot.test(v),'INVALID_STRING');
   if(properties[k].pattern)need(/^[1-9][0-9]{0,5}$/.test(v),'QUANTITY')
 }
 return rewrite(t.steps,v=>{const m=v.match(slot);return m?a[m[1]]:v})
}
function claim(p,t,a,steps,journal){
 const operation=a._operation;
 const fingerprint=sha(json([p.origin,p.evidence_sha256,t.name,steps]));
 const key=sha(json([p.origin,operation]));
 const file=path.join(journal,key),receipt=file+'.result';
 fs.mkdirSync(journal,{mode:0o700,recursive:true});
 if(!fs.existsSync(file)&&fs.existsSync(receipt))throw new Refusal('LEDGER_INCONSISTENT');
 try{save(file,{operation,fingerprint})}
 catch(e){
  if(e.code!=='EEXIST')throw e;
  let prior,marker;
  try{marker=load(file);prior=load(receipt)}catch{}
  const status=marker&&marker.fingerprint!==fingerprint?'CONFLICT':prior?.fingerprint===fingerprint?prior.status:'UNKNOWN';
  return {duplicate:true,operation,status,sent:false,retries:0,fingerprint}
 }
 return {receipt,operation,fingerprint}
}
function notice(t){
 return t.effects.some(e=>e.method==='PUT'&&e.fields?.length>1)?
   '网站使用整表单保存，未编辑字段也可能被重写。请核验空值、备注和其他已有字段。':''
}
async function call(p,t,a,journal){
 const steps=prepare(t,a);
 if(t.write&&a._execute!==true)return {status:'PREVIEW',operation:a._operation,tool:t.name,origin:p.origin,effect:t.description,warning:notice(t),inputs:Object.fromEntries(Object.entries(a).filter(([k])=>!k.startsWith('_'))),loginEffects:p.loginEffects,expectedWrites:t.effects,sent:false};
 need(user&&password,'LOGIN_ENV_REQUIRED');
 const gate=t.write?claim(p,t,a,steps,journal):{};
 if(gate.duplicate)return gate;
 const record={tool:t.name,operation:gate.operation,fingerprint:gate.fingerprint,reads:[],retries:0};
 let c,step=-1;
 try{
  c=await openBrowser(p.origin,[...p.loginEffects,...t.effects]);
  for(const s of p.login)await c.run(s,true);
  await c.settleLogin();
  need(!c.blocked.includes('UNOBSERVED_MUTATION'),'LOGIN_DRIFT');
  for(const s of steps){
    step++;
    const value=await c.run(s);
    need(!c.blocked.includes('UNOBSERVED_MUTATION'),'UNOBSERVED_MUTATION');
    if(s.op==='read'){
      record.reads.push({step,value});
      if(t.readChecks[step])need(value===a[t.readChecks[step]],'VALUE_CHANGED')
    }
  }
  const writes=c.trail.filter(r=>r.phase==='business'&&mut(r));
  need(writes.length===t.effects.length&&writes.every(r=>okStatus(r.status)),'NO_VERIFIED_ACK');
  record.status='ACK'
 }catch(e){record.status=c?.dispatched?'UNKNOWN':'REJECTED';record.reason=reason(e);record.failedStep=step}
 finally{
  record.sent=!!c?.dispatched;record.observed=c?.trail.filter(r=>r.phase==='business'&&mut(r))||[];
  record.loginRequests=c?.trail.filter(r=>r.phase==='login'&&mut(r))||[];
  if(c?.denials.length)record.denied=c.denials;
  record.unexpectedBlocked=c?.blocked.filter(x=>x==='UNOBSERVED_MUTATION').length||0;
  if(c)try{await c.close()}catch{record.cleanup='UNKNOWN';record.status='UNKNOWN'}
 }
 if(t.write){
  try{save(gate.receipt,{operation:gate.operation,fingerprint:gate.fingerprint,status:record.status})}
  catch{record.status='UNKNOWN';record.reason='RECEIPT_UNAVAILABLE'}
 }
 return record
}
async function serve(p,journal){
 const input=readline.createInterface({input:process.stdin,crlfDelay:Infinity});
 for await(const line of input){
  let msg;try{need(line.length<131072,'FRAME_SIZE');msg=JSON.parse(line)}catch{print({jsonrpc:'2.0',id:null,error:{code:-32700,message:'Invalid input'}});continue}
  if(!object(msg)||!Object.hasOwn(msg,'id'))continue;
  const res={jsonrpc:'2.0',id:msg.id},params=msg.params||{};
  if(msg.method==='initialize')res.result={serverInfo:{name:'agentos-observed',version:'0.5.4'},protocolVersion:['2025-11-25','2025-03-26','2024-11-05'].includes(params.protocolVersion)?params.protocolVersion:'2025-06-18',capabilities:{tools:{}}};
  else if(msg.method==='ping')res.result={};
  else if(msg.method==='tools/list')res.result={tools:p.tools.map(t=>({name:t.name,description:t.description+' '+notice(t)+' 隔离浏览器登录可能触发偏好同步。'+(t.write?'默认预览，_execute=true 才写入。UNKNOWN 需独立核验。':'只查询业务数据。'),inputSchema:t.inputSchema,annotations:{readOnlyHint:!t.write&&!p.loginEffects.length,destructiveHint:t.write,openWorldHint:true}}))};
  else if(msg.method==='tools/call'){
   let v;try{const t=p.tools.find(t=>t.name===params.name);need(t,'UNKNOWN_TOOL');v=await call(p,t,params.arguments??{},journal)}
   catch(e){v={status:'INVALID',reason:reason(e),sent:false}}
   res.result={isError:!['PREVIEW','ACK'].includes(v.status),structuredContent:v,content:[{type:'text',text:json(v)}]}
  }else res.error={code:-32601,message:'Method not found'};
  print(res)
 }
}
module.exports={compile,validate,prepare,network,originOf,claim,call};

async function main(){
 const [cmd,...args]=process.argv.slice(2);
 const opt=k=>args[args.indexOf(k)+1],arg=k=>{need(args.includes(k)&&opt(k),'ARGUMENT');return opt(k)};
 if(cmd==='observe')return observe(originOf(arg('--url')),arg('--out'));
 if(cmd==='compile'){
  const bytes=read(arg('--trace'));
  const pack=compile(JSON.parse(bytes),load(arg('--recipe')),sha(bytes));
  const f=arg('--out');save(f,pack);
  print({tools:pack.tools.map(t=>t.name),digest:sha(read(f)),evidence:pack.evidence_sha256});return
 }
 if(cmd==='serve'){
  const b=read(arg('--pack'));need(sha(b)===arg('--digest'),'PACK_DIGEST');
  const p=JSON.parse(b);validate(p);
  const journal=args.includes('--journal')?arg('--journal'):path.join(process.env.LOCALAPPDATA||process.env.HOME,'AgentOS','observed-journal');
  return serve(p,journal)
 }
 throw new Refusal('COMMAND')
}
if(require.main===module)main().catch(e=>{console.error(reason(e));process.exitCode=1});
