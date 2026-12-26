// Isolated single-field creation workflow, no application URLs or business routes.
import {spawn,spawnSync} from 'node:child_process';
import {createInterface} from 'node:readline';
import {parseArgs} from 'node:util';
import {resolve,join} from 'node:path';
import {mkdirSync,readFileSync,writeFileSync,lstatSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {createHash} from 'node:crypto';

const need=(ok,reason)=>{if(!ok) throw Error(reason)};
const normalized=s=>(s||'').trim().toLowerCase().replace(/\s+/g,' ');
function unique(xs,label){
  need(xs.length===1,xs.length?'AMBIGUOUS_'+label:'NO_'+label);
  return xs[0];
}
function buttons(view){
  return [...view.tree.matchAll(/^\s*-\s+(button|link)\s+"([^"]+)"/gm)].map(([,role,name])=>({role,name}));
}
function textboxes(view){
  return [...view.tree.matchAll(/^\s*-\s+textbox(?: +"([^"]*)")?/gm)].map(m=>m[1]||'');
}
function pick(view,pattern,label){
  return unique(buttons(view).filter(x=>pattern.test(normalized(x.name))),label);
}
export function login(view) {
  const inputs=view.hints||[], fields=inputs.filter(h=>['text','password','email','tel'].includes(h.type));
  need(fields.length===2&&fields.filter(h=>h.type==='password').length===1,'LOGIN_FORM');
  const name=unique(fields.filter(x=>x.type!=='password'),'USER');
  const label=name.labels?.find(Boolean)||name.aria;
  const target=label?{label}:{placeholder:name.placeholder};
  need(/user|account|email|e-mail|账号|邮箱|用户名/i.test(label||name.placeholder||''),'USER_FIELD');
  return [{op:'fill',target,credential:'user'},{op:'fill',target:{type:'password'},credential:'password'},
    {op:'activate',target:pick(view,/^(login|log in|sign in|登录)$/,'LOGIN')}];
}
export function firstAction(view,kind) {
  const kinds={folder:/^(?:new|add|create) (folder|directory)$|^(新建|创建)(文件夹|目录)$/,
    project:/^(?:new|add|create) project$|^(新建|创建)项目$/,
    list:/^(?:new|add|create) list$|^(新建|创建)列表$/};
  need(Object.hasOwn(kinds,kind),'UNSUPPORTED_INTENT');
  return pick(view,kinds[kind],'NEW');
}
export function creation(before,dialog) {
  const prior=textboxes(before), current=textboxes(dialog);
  const name=unique(current.filter(t=>!prior.includes(t)),'NEW_FIELD');
  need(current.filter(s=>s===name).length===1,'AMBIGUOUS_FIELD');
  need(!/password|secret|token|密码|密钥/i.test(name),'CREDENTIAL_FIELD');
  need((dialog.hints||[]).filter(h=>h.type==='password').length===0,'DIALOG_AUTH');
  const target=pick(dialog,/^(create|add|save|创建|新增|保存|新建)$/,'CONFIRM');
  need(!buttons(before).some(c=>c.role===target.role&&c.name===target.name),'UNCHANGED_CONFIRM');
  return {field:{role:'textbox',name},target};
}
export async function explore({exe,url,kind,name,out,allowCreate}) {
  need(/^http:\/\/127\.0\.0\.1:[1-9]\d{3,4}\/?$/.test(url)&&new URL(url).port>=1024,'LOOPBACK');
  need(typeof name==='string'&&/^[\p{L}\p{N}_-]{2,60}$/u.test(name),'SYNTHETIC_LABEL');
  need(['folder','project','list'].includes(kind),'UNSUPPORTED_INTENT');
  need(allowCreate===undefined||typeof allowCreate==='boolean','CREATE_FLAG');
  need(process.env.AGENTOS_WEB_USER&&process.env.AGENTOS_WEB_PASSWORD,'LOGIN_ENV_REQUIRED');
  const root=resolve(out), command=resolve(exe);
  need(lstatSync(command).isFile(),'EXE_REQUIRED');
  mkdirSync(root,{mode:0o700});
  const file=s=>join(root,s+'.json');
  const child=spawn(command,['observe','--url',url,'--out',file('trace')],{windowsHide:true,stdio:['pipe','pipe','inherit']});
  const done=new Promise(resolveDone=>{
    child.once('error',()=>resolveDone([-1]));
    child.once('exit',code=>resolveDone([code]));
  });
  child.stdin.on('error',()=>{}); // Premature termination is checked by response and exit code.
  const stream=createInterface({input:child.stdout})[Symbol.asyncIterator]();
  const frames=[],attempted=[],summary={kind,allowCreate:!!allowCreate,submitted:false,attempted};
  const safe=s=>!s.includes(process.env.AGENTOS_WEB_PASSWORD)&&!s.includes(process.env.AGENTOS_WEB_USER);
  async function step(action,phase='business') {
    attempted.push({phase,op:action.op});
    child.stdin.write(JSON.stringify({...action,phase})+'\n');
    const {value}=await stream.next();
    need(value&&safe(value),'MISSING_OR_UNREDACTED_RESPONSE');
    const res=JSON.parse(value);
    need(res.ok,res.error||'OBSERVE');
    if(action.op==='finish')return;
    frames.push({index:res.index,view:{tree:res.view.tree}});
    const mutations=res.network.filter(x=>!['GET','HEAD','OPTIONS'].includes(x.method));
    if(phase==='business')need(mutations.length===(summary.submitted&&action.op==='activate'?1:0),'UNEXPECTED_EFFECT');
    return res;
  }
  try{
    let {view}=await step({op:'home'},'login');
    for(const instruction of login(view))({view}=await step(instruction,'login'));
    const target=firstAction(view,kind);
    await step({op:'expect',target},'login');
    await step({op:'expect',target:{text:name},absent:true});
    summary.candidate=target;
    if(allowCreate!==true){summary.status='PREVIEW';return summary}
    const dialog=(await step({op:'activate',target})).view;
    const plan=creation(view,dialog);
    await step({op:'fill',target:plan.field,value:name});
    summary.submitted=true;
    await step({op:'activate',target:plan.target});
    const result=await step({op:'read',target:{text:name}});
    need(result.output===name,'READBACK_MISMATCH');
    summary.status='MATCH';
  } catch(e){
    summary.status=summary.submitted?'UNKNOWN':'STOPPED';
    summary.reason=/^[A-Z_]+$/.test(e.message)?e.message:'OBSERVATION_FAILED';
    throw Error(summary.reason);
  } finally {
    try {if(child.exitCode===null)await step({op:'finish'})}
    finally {
      child.stdin.end();
      const [code]=await done;
      writeFileSync(file('summary'),JSON.stringify(summary,null,2)+'\n',{mode:0o600,flag:'wx'});
      writeFileSync(file('views'),JSON.stringify(frames,null,2)+'\n',{mode:0o600,flag:'wx'});
      need(code===0,'OBSERVER_EXIT');
    }
  }
  const env={...process.env};
  delete env.AGENTOS_WEB_USER;delete env.AGENTOS_WEB_PASSWORD;
  for(const args of [
    ['discover','--trace',file('trace'),'--views',file('views'),'--out',file('graph'),'--recipe',file('recipe')],
    ['compile','--trace',file('trace'),'--recipe',file('recipe'),'--out',file('workflow.mcp')]
  ]){
    const run=spawnSync(command,args,{env,windowsHide:true,encoding:'utf8',timeout:20000});
    need(run.status===0,args[0].toUpperCase()+'_FAILED');
  }
  return {status:summary.status,tools:JSON.parse(readFileSync(file('workflow.mcp'))).tools.map(t=>t.name),
    digest:createHash('sha256').update(readFileSync(file('workflow.mcp'))).digest('hex')};
}
if(process.argv[1]&&import.meta.url===pathToFileURL(resolve(process.argv[1])).href) {
  const {values}=parseArgs({options:{exe:{type:'string'},url:{type:'string'},kind:{type:'string'},name:{type:'string'},out:{type:'string'},'allow-create':{type:'boolean'}}});
  try{console.log(JSON.stringify(await explore({...values,allowCreate:values['allow-create']})))}
  catch(e){console.error(/^[A-Z_]+$/.test(e.message)?e.message:'EXPLORATION_FAILED');process.exitCode=1}
}