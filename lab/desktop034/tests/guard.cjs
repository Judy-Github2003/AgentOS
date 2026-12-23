const {spawnSync}=require("node:child_process");
const fs=require("node:fs"),path=require("node:path"),assert=require("node:assert/strict");
assert.match(process.env.AGENTOS_TEST_DESKTOP||"",/^AgentOS-Test-[a-f0-9]{32}$/);
const root=process.argv[2], cwd=path.join(root,"guard");
fs.mkdirSync(cwd);
for(const input of ["missing","mismatch"]){
  const env={...process.env};
  if(input==="missing")delete env.AGENTOS_TEST_DESKTOP;
  else env.AGENTOS_TEST_DESKTOP="AgentOS-Test-wrong";
  const result=spawnSync(path.join(root,"Fixture.exe"),[],{env,cwd,windowsHide:true,timeout:8000});
  assert.equal(result.status,9);
  assert.equal(fs.existsSync(path.join(cwd,"hwnd.txt")),false);
  assert.equal(fs.existsSync(path.join(cwd,"ledger.txt")),false);
  console.log(JSON.stringify({test:input,exit:result.status,fixtureWindow:false,fixtureLedger:false,pass:true}));
}
