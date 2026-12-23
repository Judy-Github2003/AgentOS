'use strict';
const fs=require('node:fs'),path=require('node:path'),{spawnSync}=require('node:child_process');
const [py,studio,chrome,run]=process.argv.slice(2),desktop=process.env.AGENTOS_TEST_DESKTOP;
if (!/^AgentOS-Test-[a-f0-9]{32}$/.test(desktop)||!path.isAbsolute(run)||!/^run-[\da-f]{32}$/.test(path.basename(run))) throw Error('Need fresh non-interactive desktop');
const env={AGENTOS_TEST_DESKTOP:desktop,AGENTOS_TEST_PARENT:String(process.pid),AGENTOS_TEST_RUNNER:String(process.ppid)};
for (const k of ['SystemRoot','SystemDrive','windir','ComSpec','ProgramFiles','ProgramFiles(x86)','ProgramW6432','CommonProgramFiles','ProgramData','PROCESSOR_ARCHITECTURE','NUMBER_OF_PROCESSORS']) if(process.env[k]) env[k]=process.env[k];
env.PATH=path.join(env.SystemRoot,'System32')+';'+env.SystemRoot;
for (const key of ['AGENTOS_LIVE_HOME','APPDATA','LOCALAPPDATA','USERPROFILE','TMP','TEMP']) {
  env[key]=path.join(run,key);
  fs.mkdirSync(env[key]);
}
const child=spawnSync(py,['-I','-B','-X','utf8',path.join(__dirname,'test.py'),studio,chrome,run,process.execPath],{cwd:run,env,windowsHide:true,timeout:120000,encoding:'utf8'});
fs.writeFileSync(path.join(run,'runner.json'),JSON.stringify({pid:process.pid,ppid:process.ppid,python:child.pid,desktop,status:child.status,error:child.error?.message,stderr:child.stderr,stdout:child.stdout},null,2));
if(child.stderr)process.stderr.write(child.stderr);
if(child.error)process.stderr.write(child.error.message);
process.exitCode=child.status===null?125:child.status;
