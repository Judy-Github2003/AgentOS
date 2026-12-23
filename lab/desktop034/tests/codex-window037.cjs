// Invoke with Isolated.exe node.exe codex-window037.cjs python.exe Studio.exe codex.exe Fixture.exe <fresh output>
'use strict'
const fs = require("node:fs"), path = require("node:path"), assert = require("node:assert/strict");
const {spawnSync} = require("node:child_process");
const [py,studio,cli,fixture,root] = process.argv.slice(2);
assert.match(process.env.AGENTOS_TEST_DESKTOP || "", /^AgentOS-Test-[0-9a-f]{32}$/);
assert([py,studio,cli,fixture,root].every(p => path.isAbsolute(p)));
assert.equal(path.basename(fixture).toLowerCase(), "fixture.exe");
assert.equal(path.basename(cli).toLowerCase(), "codex.exe");
fs.mkdirSync(root, {recursive:false});
const env = {
  AGENTOS_TEST_DESKTOP:process.env.AGENTOS_TEST_DESKTOP,
  AOS_TEST_PARENT:String(process.pid), AOS_TEST_RUNNER:String(process.ppid),
};
for(const key of ["SystemRoot","SYSTEMDRIVE","windir","ComSpec","ProgramFiles","ProgramFiles(x86)","PROCESSOR_ARCHITECTURE","PATHEXT"]) {
  if(process.env[key]) env[key] = process.env[key];
}
env.PATH = path.join(env.SystemRoot,"System32")+";"+env.SystemRoot;
for(const key of ["USERPROFILE","LOCALAPPDATA","APPDATA","TEMP","TMP","CODEX_HOME"]) {
  env[key]=path.join(root,key);
  fs.mkdirSync(env[key]);
}
const child = spawnSync(py, ["-I","-B","-X","utf8",path.join(__dirname,"codex-window037.py"),studio,cli,fixture,root], {
  windowsHide:true,env,cwd:root,timeout:135000,encoding:"utf8"
});
fs.writeFileSync(path.join(root,"runner.json"),JSON.stringify({status:child.status,desktop:env.AGENTOS_TEST_DESKTOP,stderr:child.stderr,error:child.error?.message},null,2));
if(child.stderr) process.stderr.write(child.stderr);
if(child.stdout) process.stdout.write(child.stdout);
process.exitCode = child.status ?? 127;
