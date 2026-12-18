import {createHash, randomBytes, randomUUID} from 'node:crypto';
import {mkdirSync,readFileSync,writeFileSync,appendFileSync,openSync,closeSync,existsSync} from 'node:fs';
import {spawnSync, spawn} from 'node:child_process';
import {createServer} from 'node:net';
import {once} from 'node:events';
import {join,resolve} from 'node:path';
import {setTimeout as wait} from 'node:timers/promises';
import assert from 'node:assert/strict';
export const root=import.meta.dirname;
export const sha=b=>createHash('sha256').update(b).digest('hex');
export function runChild(program,args,options={}){
 const r=spawnSync(program,args,{cwd:root,windowsHide:true,encoding:'utf8',timeout:60000,maxBuffer:16*1024*1024,...options});
 if(r.status!==0)throw new Error('Local subprocess failed '+program.split(/[\\/]/).at(-1)+' '+(r.error?.code??r.status));
 return r.stdout;
}
async function port(){
 const server=createServer();server.listen(0,'127.0.0.1');await once(server,'listening');
 const num=server.address().port;
 await new Promise(r=>server.close(r));return num;
}
export async function isolated(work){
 const id=randomUUID().replaceAll('-','');
 const runtime=join(root,'runtime',id), out=join(root,'evidence',id), exe=join(root,'runtime','gitea.exe');
 const expected='d9ed1fc48ec33a8cb97d7fed3882b4e159efc3fcae3a77d0d240e250d5bf6e21';
 assert.equal(sha(readFileSync(exe)),expected);
 mkdirSync(runtime,{recursive:true});mkdirSync(out,{recursive:true});
 const write=(name,value)=>writeFileSync(join(out,name),typeof value==='string'||Buffer.isBuffer(value)?value:JSON.stringify(value,null,2)+'\n');
 const log=(name,row)=>appendFileSync(join(out,name),JSON.stringify(row)+'\n');
 const base=runtime.replaceAll('\\','/'), cfg=join(runtime,'app.ini'), home=join(runtime,'home');
 for(const d of ['home','home/AppData','home/Local','custom','tmp','data','repos','logs'])mkdirSync(join(runtime,d),{recursive:true});
 const p=await port(), origin='http://127.0.0.1:'+p;
 const env={};
 for(const k of ['SystemRoot','WINDIR','SystemDrive','ComSpec','PATH','PATHEXT','ProgramFiles','ProgramW6432','NUMBER_OF_PROCESSORS'])if(process.env[k])env[k]=process.env[k];
 Object.assign(env,{HOME:home,USERPROFILE:home,APPDATA:join(home,'AppData'),LOCALAPPDATA:join(home,'Local'),
 TEMP:join(runtime,'tmp'),TMP:join(runtime,'tmp'),GIT_CONFIG_NOSYSTEM:'1',GIT_CONFIG_GLOBAL:join(home,'.gitconfig'),
 GIT_TERMINAL_PROMPT:'0',GITEA_WORK_DIR:runtime,GITEA_CUSTOM:join(runtime,'custom'),GOMAXPROCS:'3'});
 const secret=()=>randomBytes(42).toString('hex');
 writeFileSync(cfg,[
 'APP_NAME = AgentOS isolated trial','RUN_MODE = prod','[database]','DB_TYPE = sqlite3','PATH = '+base+'/data/trial.db',
 '[server]','APP_DATA_PATH = '+base+'/data','DOMAIN = 127.0.0.1','HTTP_ADDR = 127.0.0.1','HTTP_PORT = '+p,'ROOT_URL = '+origin+'/',
 'DISABLE_SSH = true','START_SSH_SERVER = false','OFFLINE_MODE = true','LFS_START_SERVER = false','LANDING_PAGE = login',
 '[repository]','ROOT = '+base+'/repos','DEFAULT_PRIVATE = private','FORCE_PRIVATE = true','[repository.upload]','ENABLED = false',
 '[security]','INSTALL_LOCK = true','SECRET_KEY = '+secret(),'INTERNAL_TOKEN = '+secret(),'DISABLE_GIT_HOOKS = true',
 '[oauth2]','ENABLED = false','JWT_SECRET = '+secret(),
 '[mailer]','ENABLED = false','[actions]','ENABLED = false','[packages]','ENABLED = false','[federation]','ENABLED = false',
 '[mirror]','ENABLED = false','[service]','DISABLE_REGISTRATION = true','REQUIRE_SIGNIN_VIEW = true','ENABLE_NOTIFY_MAIL = false',
 '[cron]','ENABLED = false','[picture]','DISABLE_GRAVATAR = true','ENABLE_FEDERATED_AVATAR = false',
 '[log]','ROOT_PATH = '+base+'/logs','MODE = console','LEVEL = Warn','[other]','ENABLE_SITEMAP = false',
 '[openid]','ENABLE_OPENID_SIGNIN = false','ENABLE_OPENID_SIGNUP = false','[api]','ENABLE_SWAGGER = true',''
 ].join('\n'),{flag:'wx'});
 const db=join(runtime,'data','trial.db'), flags=['--work-path',runtime,'--config',cfg];
 const owner='lab'+id.slice(0,8),repo='board-'+id.slice(-8);
 const cli=(...args)=>runChild(exe,[...flags,...args],{cwd:runtime,env});
 const tok=(name,scopes)=>{
   const raw=cli('admin','user','generate-access-token','--username',owner,'--token-name',name,'--scopes',scopes,'--raw').trim().split(/\r?\n/).at(-1);
   assert.ok(/^[a-f0-9]{40,64}$/i.test(raw),'bad token output');return raw;
 };
 let proc;
 let phase='migrate';
 const mark=(step)=>{phase=step;log('steps.jsonl',{step,utc:new Date().toISOString()});};
 console.log('trial',id);
 try{
   mark('migrate');cli('migrate');assert.ok(existsSync(db));
   mark('isolated identity');cli('admin','user','create','--username',owner,'--email',owner+'@example.invalid','--random-password','--random-password-length','36','--must-change-password=false');
   mark('scoped identities');const setup=tok('setup','write:repository,write:user'),writer=tok('create','write:issue,read:repository'),reader=tok('view','read:issue,read:repository');
   mark('serve on loopback');const logfile=openSync(join(runtime,'service.log'),'wx');
   try{proc=spawn(exe,[...flags,'web'],{cwd:runtime,env,windowsHide:true,stdio:['ignore',logfile,logfile]});}finally{closeSync(logfile)}
   let ok=false;
   for(let n=0;n<160;n++){
     if(proc.exitCode!=null)break;
     try{const response=await fetch(origin+'/api/v1/version',{redirect:'error',signal:AbortSignal.timeout(1600),headers:{Authorization:'token '+setup}});
       if(response.ok&&(await response.json()).version==='1.27.3'){ok=true;break}}
     catch{}
     await wait(150);
   }
   assert.ok(ok,'local version check failed');
   write('instance.json',{id,owner,repo,host:'127.0.0.1',port:p,version:'1.27.3',process:proc.pid,sha256:expected,private:true,actions:false,ssh:false,mail:false,registration:false});
   const api=async(path,token,payload)=>{
     assert.match(path,/^\/[a-zA-Z0-9._/\-]+$/);
     const res=await fetch(origin+path,{method:payload?'POST':'GET',headers:{Authorization:'token '+token,'Content-Type':'application/json'},body:payload?JSON.stringify(payload):undefined,redirect:'error',signal:AbortSignal.timeout(10000)});
     const txt=await res.text();let val;try{val=JSON.parse(txt)}catch{val={}}
     return {status:res.status,val,txt};
   };
   mark('schema retrieval');
   const meta=await api('/swagger.v1.json',setup);
   assert.equal(meta.status,200);assert.ok(meta.val.paths,'schema not available');
   write('swagger.json',meta.txt);
   mark('blind discovery');
   const tool=join(root,'bin','agentos-discover.exe'),intent='create issue';
   const receipt={utc:new Date().toISOString(),discover:sha(readFileSync(tool)),source:sha(readFileSync(join(root,'src/discovery.rs'))),intent,input:sha(meta.txt),paths:Object.keys(meta.val.paths).length,operations:Object.values(meta.val.paths).flatMap(row=>Object.keys(row).filter(k=>['get','put','patch','post','delete','head','options'].includes(k))).length};
   write('inputs.json',receipt);
   const choice=JSON.parse(runChild(tool,[intent],{input:meta.txt,cwd:home,env}));
   write('choice.json',choice);
   console.log('selected',choice.operationId,choice.path,choice.schema.required);
   assert.equal(choice.specSha256,receipt.input);
   mark('fixture setup');
   const created=await api('/api/v1/user/repos',setup,{name:repo,private:true,auto_init:false});
   if(created.status!==201) console.warn('Setup rejected',String(created.val.message).replace(/[a-f0-9]{32,}/gi,'[redacted]').slice(0,150));
   assert.equal(created.status,201,'repository setup status '+created.status);
   const info=created.val;
   assert.equal(info.owner.login,owner);assert.equal(info.name,repo);assert.equal(info.private,true);
   assert.ok(info.has_issues&&!info.archived);
   write('repository.json',{owner,repo,id:info.id,private:info.private,hasIssues:info.has_issues,archived:info.archived,permissions:info.permissions,isEmpty:info.empty});
   const audit=()=>JSON.parse(runChild(process.execPath,['--no-warnings',join(root,'audit.mjs'),db,owner,repo]));
   mark('empty read-only snapshot');const before=audit();write('before.json',before);assert.deepEqual(before.issues,[]);
   await work({id,owner,repo,origin,api,meta:meta.val,out,runtime,db,writer,reader,choice,audit,mark,write,log,before,info,env});
   mark('complete');
 }catch(e){write('failure.json',{phase,kind:e.code??e.name});console.error('failed step:',phase);throw e}
 finally{
  if(proc&&proc.exitCode===null&&proc.signalCode===null){
   const end=once(proc,'exit');proc.kill();await end;
  }
  write('stopped.json',{pid:proc?.pid??null,exited:!proc||proc.exitCode!==null||proc.signalCode!==null,utc:new Date().toISOString()});
 }
}
