'use strict';
// No browser, model or network access. Discovery consumes only observation data.
const fs = require('node:fs');
const {createHash} = require('node:crypto');
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const need = (ok, code) => { if (!ok) throw new Error(code); };
const object = x => x !== null && typeof x === 'object' && !Array.isArray(x);
const methods = ['GET','HEAD','OPTIONS','POST','PUT','PATCH','DELETE'];
const mutation = x => !['GET','HEAD','OPTIONS'].includes(x.method);
const secret = /password|secret|authorization|cookie|bearer|credential|session|api.?key|token|csrf|验证码|密码|密钥/i;
const sensitiveAction = /remove|delete|destroy|reset|revoke|logout|sign.?out|sign.?up|register|erase|upload|purchase|payment|transfer|share|invite|删除|清除|付款|转账|邀请|上传|共享|退出/i;
const operations = ['home','reload','expect','activate','fill','select','check','press','read'];
const loginRoute = /(?:^|\/)(?:log[-_]?in|sign[-_]?in|auth|sessions?)(?:\/|$)/i;
const validRole = /^(button|link|option|textbox|combobox|spinbutton|searchbox|checkbox|radio|menuitem|tab|switch|slider|dialog|form|heading)$/;
const fieldRole = /^(textbox|combobox|spinbutton|searchbox|checkbox|radio|slider|switch)$/;
function text(x) {
  if(typeof x !== 'string' || !x || /[\x00-\x1f]/.test(x)) return '';
  if(secret.test(x)||x.includes('@')||/\[[a-z]+\]/i.test(x)||/[A-Za-z0-9_-]{30,}/.test(x))return '[protected]';
  return x.slice(0,100);
}
function target(t) {
  if(!t)return undefined;
  return {role:text(t.role)||['text','title','placeholder','type','label','kind'].find(k=>t[k])||'unknown',
    name:t.type==='password'?'[protected]':text(t.name??t.label??t.text??t.placeholder??t.title)};
}
function controls(tree) {
  const result=[];
  for(const line of tree.split('\n')){
    const match=line.match(/^\s*-\s+([a-z]+)(?:\s+"([^"]*)")?/);
    if(!match||!validRole.test(match[1]))continue;
    const role=match[1], name=text(match[2]);
    result.push({role,name,category:fieldRole.test(role)?'field':role==='link'?'link':
      ['form','dialog','heading'].includes(role)?'context':'action'});
    need(result.length<=1000,'VIEW_TOO_LARGE');
  }
  return result;
}
function validateTrace(trace) {
  need(trace?.schema==='agentos.observation.v1'&&/^http:\/\/127\.0\.0\.1:[1-9][0-9]{3,4}$/.test(trace.origin),'TRACE_ORIGIN');
  const port=Number(trace.origin.split(':').at(-1));
  need(port>=1024&&port<=65535,'PORT');
  const a=trace.actions;
  need(Array.isArray(a)&&a.length>0&&a.length<=1000,'TRACE_SIZE');
  a.forEach((s,i)=>{
    need(s?.index===i&&typeof s.ok==='boolean','ACTION_INDEX');
    if(!s.ok)return;
    need(['login','business'].includes(s.phase)&&operations.includes(s.step?.op)&&/^[0-9a-f]{64}$/.test(s.pageHash),'ACTION');
    need(Array.isArray(s.network)&&s.network.every(n=>methods.includes(n.method)&&n.phase===s.phase&&Number.isInteger(n.status)&&
      typeof n.path==='string'&&/^\/[^?#\s\\]*$/.test(n.path)&&(!n.fields||Array.isArray(n.fields))),'NETWORK');
  });
}
function summarizeAction(a) {
  const effects=a.network.filter(mutation);
  return {step:a.index,phase:a.phase,op:a.step.op,target:target(a.step.target),
    expectation:a.step.op==='expect'?(a.step.absent?'absent':'present'):undefined,
    outcome:effects.length?effects.every(e=>e.status>=200&&e.status<300)?'http-ok':'check-response':
      a.step.op==='read'?'read-result':a.step.op==='expect'?'condition-met':'control-only'};
}
function effect(a,e){
  const fields=(e.fields||[]).filter(k=>typeof k==='string'&&/^[a-zA-Z_][\w-]{0,63}$/.test(k)&&!secret.test(k));
  const route=e.path.split('/').map(k=>!k?'':/^[\w:.-]{1,30}$/.test(k)&&!secret.test(k)?k:':hidden').join('/');
  return {step:a.index,phase:a.phase,method:e.method,route,status:e.status,fields,
    risk:e.method==='PUT'&&fields.length>1?'bulk-save':route.includes(':hidden')?'partial-route':'unconfirmed-impact'};
}
function generateRecipe(trace) {
  validateTrace(trace);
  const actions=trace.actions;
  need(actions.every(x=>x.ok),'FAILED_STEP');
  const first=actions.findIndex(a=>a.phase==='business');
  need(first>0&&first<=20&&actions[0].step.op==='home','LOGIN_BOUNDARY');
  const auth=actions.slice(0,first), business=actions.slice(first);
  need(business.length<=80&&business.every(a=>a.phase==='business'),'PHASE_MIX');
  need(auth.every(a=>a.step.op!=='fill'||['password','user'].includes(a.step.credential))&&
    ['user','password'].every(key=>auth.filter(a=>a.step.credential===key).length===1),'LOGIN_SLOTS');
  for(const a of actions) {
    for(const n of a.network.filter(mutation)){
      need(['POST','PUT','PATCH'].includes(n.method)&&n.status>=200&&n.status<300,'EFFECT_RESPONSE');
      need(!sensitiveAction.test(n.path),'REVIEW_ACTION');
      if(a.phase==='login')need(n.method==='POST'&&loginRoute.test(n.path),'REVIEW_LOGIN_EFFECT');
    }
    if(a.step.op==='activate')need(!sensitiveAction.test(target(a.step.target)?.name),'REVIEW_ACTION');
  }
  need(auth.flatMap(a=>a.network.filter(mutation)).length===1,'REVIEW_LOGIN_COUNT');
  const writes=business.filter(a=>a.network.some(mutation));
  need(business.flatMap(a=>a.network.filter(mutation)).length<=1,'MULTIPLE_EFFECTS');
  const write=writes.length===1;
  const last=business.at(-1);
  need(last.step.op==='read'&&(!write||last.index>writes[0].index),'READBACK_REQUIRED');
  const bindings={}, values=new Map();
  for(const a of business) {
    const s=a.step;
    if(!['fill','select'].includes(s.op))continue;
    const v=s.value;
    need(typeof v==='string'&&v.trim()===v&&v.length>0&&v.length<=255&&!v.includes('{{')&&!secret.test(JSON.stringify(s.target))&&
      text(v)!=='[protected]'&&!/[\x00-\x1f]/.test(v),'FIELD_REVIEW');
    need(!values.has(v),'AMBIGUOUS_BINDING');
    const key='field'+(values.size+1), n=target(s.target);
    values.set(v,key);
    bindings[key]={description:n.name||'页面输入 '+(values.size),examples:[v]};
  }
  const indices=business.map(a=>a.index);
  const readChecks={};
  const t=last.step.target;
  const exact=t?.text;
  const matches=values.get(exact);
  const strong=!!matches&&!last.step.many&&(!last.step.attribute||last.step.attribute==='text');
  if(strong)readChecks[indices.length-1]=matches;
  if(write){
    need(values.size>0&&strong,'UNBOUND_RESULT');
    need(business.some(a=>a.index<writes[0].index&&['fill','select'].includes(a.step.op)&&a.step.value===exact),'BINDING_ORDER');
    need(business.some(a=>a.index<writes[0].index&&a.step.op==='expect'&&a.step.absent===true&&
      a.step.target?.text===exact),'NO_ABSENCE_CHECK');
    need(['activate','press'].includes(writes[0].step.op),'UNBOUND_EFFECT');
  }
  const submit=write?target(writes[0].step.target)?.name:'';
  const tools=[{name:write?'workflow.submit':'workflow.read',description:write?
    '在当前页面确认目标不存在，'+(submit||'提交')+'后查回同名记录。字段和权限仍需核实。':'重放已观察的页面查询并读取目标。',
    write,indices,bindings,readChecks}];
  // A fresh browser may open a different route. Keep this extra tool only
  // when absence and result use exactly the same target on the landing page.
  if(write&&business[0].step.absent===true&&business[0].step.target?.text===exact){
    tools.push({name:'workflow.verify',description:'重新登录后核对首页中唯一的同名记录。',write:false,
      indices:[last.index],bindings:{[matches]:bindings[matches]},readChecks:{0:matches}});
  }
  return {title:'页面观察生成的候选流程',login:auth.map(a=>a.index),tools};
}
function discover(trace,views=[],raw) {
  validateTrace(trace);
  need(Array.isArray(views)&&views.length<=1100,'VIEWS');
  const frames=new Map();
  for(const v of views){
    if(v?.closed===true||v?.ok===false)continue;
    const a=trace.actions[v?.index],tree=v?.view?.tree;
    need(a?.ok&&a.index===v.index&&!frames.has(v.index)&&typeof tree==='string'&&sha(tree)===a.pageHash,'VIEW_MISMATCH');
    frames.set(v.index,controls(tree));
  }
  const nodes=[],edges=[],effects=[],candidates=[],fields=[],warnings=[];
  const seen=new Map();
  let cursor='start';
  for(const a of trace.actions){
    if(!a.ok){warnings.push({step:a.index,code:'FAILED_STEP'});cursor='gap';continue}
    const controlsSeen=frames.get(a.index)||[];
    const shape=controlsSeen.length?sha(JSON.stringify(controlsSeen)):a.pageHash;
    if(!seen.has(shape)){
      const id='s'+(nodes.length+1);
      seen.set(shape,id);
      nodes.push({id,firstStep:a.index,shape,source:controlsSeen.length?'roles':'snapshot-hash',
        controls:controlsSeen.filter(c=>c.category==='context')});
      for(const c of controlsSeen){
        if(c.category==='field')fields.push({node:id,source:'view',role:c.role,name:c.name});
        if(c.category==='action'||c.category==='link')candidates.push({node:id,...c,
          status:'unverified',review:sensitiveAction.test(c.name)||!c.name||c.name==='[protected]'});
      }
    }
    const to=seen.get(shape);
    edges.push({from:cursor,to,...summarizeAction(a)});
    if(['fill','select','check'].includes(a.step.op))fields.push({node:cursor,source:'input',step:a.index,
      ...target(a.step.target),credential:!!a.step.credential});
    for(const e of a.network.filter(mutation)){
      const data=effect(a,e);effects.push(data);
      if(data.risk!=='unconfirmed-impact')warnings.push({step:a.index,code:data.risk});
    }
    cursor=to;
  }
  // A visible control is a candidate, not an inferred permission. Correlate by
  // state and exact accessible name. Keep ambiguous matches unverified.
  const byNode=new Map();
  for(const c of candidates){
    const key=JSON.stringify([c.node,c.role,c.name]);
    if(byNode.has(key))byNode.set(key,null);
    else byNode.set(key,c);
  }
  for(const e of edges){
    if(e.op!=='activate'||!e.target?.name||e.target.name==='[protected]')continue;
    const c=byNode.get(JSON.stringify([e.from,e.target.role,e.target.name]));
    if(c){
      c.status='observed';
      (c.steps??=[]).push(e.step);
      c.outcome=e.outcome;
    }
  }
  let proposal;
  try{proposal={ready:true,tools:generateRecipe(trace).tools.map(t=>t.name)}}catch(e){proposal={ready:false,reason:e.message}}
  const counts={nodes:nodes.length,edges:edges.length,views:frames.size,candidates:candidates.length,
    fields:fields.length,observedControls:candidates.filter(c=>c.status==='observed').length,loginEffects:effects.filter(e=>e.phase==='login').length,
    businessEffects:effects.filter(e=>e.phase==='business').length};
  return {schema:'agentos.discovery.graph.v1',origin:trace.origin,traceSha256:sha(raw||JSON.stringify(trace)),counts,
    proposal,nodes,edges,candidates,fields,effects,warnings};
}
function run(argv) {
  // The Rust dispatcher retains the command. Direct node invocation omits it.
  if(argv[0]==='discover')argv=argv.slice(1);
  const opts=new Map();
  for(let i=0;i<argv.length;i+=2){
    need(['--trace','--views','--out','--recipe'].includes(argv[i])&&argv[i+1]&&!opts.has(argv[i]),'ARGUMENTS');
    opts.set(argv[i],argv[i+1]);
  }
  const input=k=>{
    const f=opts.get(k);need(f&&fs.statSync(f).isFile()&&fs.statSync(f).size<8388608,'INPUT');
    return fs.readFileSync(f);
  };
  const parse=b=>{try{return JSON.parse(b.toString().replace(/^\uFEFF/,''))}catch{throw Error('JSON')}};
  const bytes=input('--trace'),trace=parse(bytes);
  const graph=discover(trace,opts.has('--views')?parse(input('--views')):[],bytes);
  const recipe=opts.has('--recipe')?generateRecipe(trace):null;
  const save=(k,obj)=>fs.writeFileSync(opts.get(k),JSON.stringify(obj,null,2)+'\n',{flag:'wx',mode:0o600});
  need(opts.get('--out')&&!fs.existsSync(opts.get('--out'))&&(!recipe||(!fs.existsSync(opts.get('--recipe'))&&
    opts.get('--recipe')!==opts.get('--out'))),'NEW_OUTPUT_REQUIRED');
  save('--out',graph);
  if(recipe)save('--recipe',recipe);
  console.log(JSON.stringify({schema:graph.schema,traceSha256:graph.traceSha256,counts:graph.counts,proposal:graph.proposal}));
}
module.exports={discover,generateRecipe,run};
if(require.main===module){
  try{run(process.argv.slice(2))}catch(e){console.error(/^[A-Z_]+$/.test(e.message)?e.message:'DISCOVERY_REFUSED');process.exitCode=1}
}
