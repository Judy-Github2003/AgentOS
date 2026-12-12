// Verify the actual H5 process restart independently of the WSL and Gateway tests.
import assert from "node:assert/strict";
import { once } from "node:events";
import { mkdir, rm, writeFile } from "node:fs/promises";
import { createServer, request } from "node:http";
import { basename, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { config, id, launch, openAdapter, operation, outDir, readJson, root, sqlSnapshot, writeJson } from "./mall-025-client.mjs";

const [input, folder] = process.argv.slice(2);
assert.ok(input && folder, "Provide the isolated Adapter executable and a fresh evidence directory.");
const adapter = resolve(input);
assert.equal(basename(adapter).toLowerCase(), "agentos-mall-adapter.exe");
const lab = "AgentOS-Mall-Hardening-025";
const project = "agentos-mall-hardening-025";
const wsl = join(process.env.SystemRoot ?? "C:/Windows", "System32/wsl.exe");
const wslEnv = {...process.env, WSL_UTF8:"1"};
const settings = await readJson(config);
assert.equal(settings.admin_base, "http://127.0.0.1:18867/api/");
assert.equal(settings.store_base, "http://127.0.0.1:18868/api/");
const out = await outDir(folder);
const run = id("H5-RESTART");
const key = run;
const fixture = join(root, "mall-025", "lifecycle-private", run);
await mkdir(fixture, {recursive:true});
const scoped = join(fixture, "mall-config.json");
const journalPath = join(fixture, "operations", "operation-" + operation("studio", key) + ".json");
const selector = ["--distribution",lab,"--user","root","--exec","docker",
  "--host=unix:///run/agentos-mall/docker.sock","--config=/run/agentos-mall/docker-cli"];
let client;
let resumed;
let withheld;
let startedRestart;
let receiptWrites = 0;
let record;
let notify;
const point = new Promise(done => {notify = done;});
const route = "/api/order/confirmReceiveOrder";

const proxy = createServer((req, response) => {
  const cut = req.method === "POST" && req.url === route;
  if (cut) receiptWrites++;
  const upstream = request({host:"127.0.0.1",port:18868,method:req.method,path:req.url,
      headers:{...req.headers,host:"127.0.0.1:18868",connection:"close"}},
    reply => {
      if (!cut) {response.writeHead(reply.statusCode, reply.headers);reply.pipe(response);return;}
      let bytes = 0;
      const data = [];
      reply.on("data", chunk => {
        bytes += chunk.length;
        if (bytes > 2 * 1024 * 1024) reply.destroy();
        else data.push(chunk);
      });
      reply.on("end", () => {
        let message;
        try {message = JSON.parse(Buffer.concat(data));} catch {}
        withheld = response;
        notify({http:reply.statusCode,code:message?.code,observedAt:new Date().toISOString()});
      });
      reply.on("error", () => response.destroy());
    });
  upstream.on("error", () => response.destroy());
  req.pipe(upstream);
});

async function command(args) {
  const result = await launch(wsl,args,wslEnv,120_000).done;
  assert.equal(result.code,0,"Dedicated H5 command failed: " + args.at(-1));
  return result;
}
const engine = args => command([...selector,...args]);
async function current(service) {
  const entry = (await engine(["ps","--no-trunc","--filter","label=com.docker.compose.project=" + project,
    "--filter","label=com.docker.compose.service=" + service,"--format","{{.ID}}"])).stdout.trim();
  assert.match(entry,/^[a-f0-9]{64}$/u);
  const info = (await engine(["inspect","--format","{{.Id}}\t{{.Name}}\t{{.State.StartedAt}}",entry])).stdout.trim();
  const [id,name,startedAt] = info.split(/\s+/);
  assert.equal(id,entry);
  assert.match(name,new RegExp("^/" + project + "-" + service + "-[0-9]+$","u"));
  assert.ok(Number.isFinite(Date.parse(startedAt)));
  return {id,name,startedAt};
}
async function healthy(port) {
  try {
    const response = await fetch("http://127.0.0.1:" + port + "/api/actuator/health",{signal:AbortSignal.timeout(1500)});
    return response.ok && (await response.json()).status === "UP";
  } catch {return false;}
}
async function wslRunning() {
  const state = await command(["--list", "--running", "--quiet"]);
  return state.stdout.replaceAll("\0","").split(/\r?\n/).map(x=>x.trim()).includes(lab);
}
async function waitPortal() {
  for (let attempt = 0; attempt < 90; attempt++) {
    if (await healthy(18868)) return;
    await delay(500);
  }
  throw Error("H5 was not ready after restart");
}

try {
  assert.ok(await wslRunning() && await healthy(18867) && await healthy(18868));
  const initialPortal = await current("mall-portal");
  const initialAdmin = await current("mall-admin");
  const initialDb = await current("mysql");
  proxy.listen(0,"127.0.0.1");
  await once(proxy,"listening");
  await writeFile(scoped,JSON.stringify({...settings,store_base:"http://127.0.0.1:" + proxy.address().port + "/api/"}),{flag:"wx"});
  client = await openAdapter(adapter,"studio",scoped);
  const call = client.call("mall.workflow.complete",{run_id:run,idempotency_key:key})
    .then(value=>({value}),error=>({error:error.message}));
  const held = await Promise.race([point,call.then(()=>null),delay(30_000,null,{ref:false})]);
  assert.equal(held?.code,200,"The original H5 receipt must have committed.");
  record = await readJson(journalPath);
  assert.equal(record.phase,"confirming_receipt");
  assert.equal(record.state,"RUNNING");
  await writeJson(join(out,"held-receipt-checkpoint.json"),{held,journal:record});
  const time = performance.now();
  startedRestart = engine(["restart","--time","2",initialPortal.id]);
  for(let attempt=0;attempt<24 && await healthy(18868);attempt++) await delay(100);
  assert.equal(await healthy(18868),false,"Expected to observe only the H5 runtime offline.");
  withheld?.destroy();
  const interruption = await call;
  assert.equal(interruption.value?.code,"unknown_outcome");
  await writeJson(join(out,"interrupted-call.json"),interruption);
  const completedRestart = await startedRestart;
  await waitPortal();
  const resumeMs = Math.round(performance.now() - time);
  const portal = await current("mall-portal");
  assert.equal(portal.id,initialPortal.id);
  assert.notEqual(portal.startedAt,initialPortal.startedAt);
  assert.deepEqual(await current("mall-admin"),initialAdmin);
  assert.deepEqual(await current("mysql"),initialDb);
  assert.ok(await wslRunning());
  assert.ok(await healthy(18867));
  await writeJson(join(out,"runtime-process-restart.json"),{confirmedOffline:true, WslRunning:true,
    initialPortal, portal, sameAdmin:initialAdmin, sameMysql:initialDb, elapsedMs:resumeMs,
    restartCommandMs:completedRestart.durationMs});
  resumed = await openAdapter(adapter,"studio",scoped);
  const reconciled = await resumed.call("mall.operation.reconcile",{idempotency_key:key});
  assert.equal(reconciled.ok,true,reconciled.message);
  assert.equal(reconciled.result.reconciled,true);
  assert.equal(reconciled.result.order_id,record.evidence.order_id);
  const replay = await resumed.call("mall.workflow.complete",{run_id:run,idempotency_key:key});
  assert.equal(replay.replayed,true);
  assert.equal(replay.result.order_sn,reconciled.result.order_sn);
  assert.equal(receiptWrites,1);
  await writeJson(join(out,"reconciliation.json"),reconciled);
  await writeJson(join(out,"same-key-replay.json"),replay);
  const sql = await sqlSnapshot(run,reconciled.result,join(out,"sql-reconciled.json"));
  assert.equal(sql.isolation.container,initialDb.id);
  assert.equal(sql.rows.duplicate_probe[0].order_count,1);
  assert.equal(sql.rows.history.filter(row=>row.status===2).length,1);
  assert.equal(sql.rows.product[0].stock,48);
  const summary = {pass:true,run,order:reconciled.result.order_sn,initial:"UNKNOWN",final:"SUCCEEDED",
    samePortalContainer:true,unchangedAdminAndMysql:true,targetedRestartMs:resumeMs,
    receiptWrites,checks:sql.checks.length};
  await writeJson(join(out,"runtime-recovery-summary.json"),summary);
  console.log(JSON.stringify(summary));
} finally {
  withheld?.destroy();
  client?.close();resumed?.close();
  proxy.closeAllConnections();proxy.close();
  await rm(scoped,{force:true});
  if(startedRestart){await startedRestart;await waitPortal();}
}
