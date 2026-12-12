import assert from "node:assert/strict";
import { createServer, request } from "node:http";
import { once } from "node:events";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import {
  config, gatewayState, id, launch, openAdapter, operation, outDir, readJson, repo, root, sha, sqlSnapshot, writeJson,
} from "./mall-025-client.mjs";

const [adapterPath, newOutput] = process.argv.slice(2);
assert.ok(adapterPath && newOutput, "provide the new lab Adapter and a fresh output directory");
const out = await outDir(newOutput);
const adapter = resolve(adapterPath);
const distro = "AgentOS-Mall-Hardening-025";
const lab = join(root, "mall-025");
const past = readFile(join(gatewayState, "mall-config.json"), "utf8");
const settings = JSON.parse((await past).replace(/^\uFEFF/, ""));
assert.equal(settings.admin_base, "http://127.0.0.1:18867/api/");
assert.equal(settings.store_base, "http://127.0.0.1:18868/api/");
const proxyPort = 18878;
const route = "/api/order/generateOrder";
const wsl = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "wsl.exe");
const run = id("WSL-CUTOFF");
const key = run;
const journalPath = (path) => join(path, "operations", "operation-" + operation("studio", key) + ".json");
const fixture = join(lab, "lifecycle-private", run);
await mkdir(fixture, {recursive:true});
const scoped = join(fixture, "mall-config.json");
await writeFile(scoped, JSON.stringify({...settings, store_base:"http://127.0.0.1:" + proxyPort + "/api/"}), {flag:"wx"});

const running = async () => {
  const data = await launch(wsl, ["--list", "--running", "--quiet"], { ...process.env, WSL_UTF8: "1" }).done;
  assert.equal(data.code, 0);
  return data.stdout.replaceAll("\0","").split(/\r?\n/).map(line => line.trim()).filter(Boolean);
};
async function health(port) {
  try {
    const response = await fetch("http://127.0.0.1:" + port + "/api/actuator/health", {
      signal: AbortSignal.timeout(3000),
    });
    return response.ok && (await response.json()).status === "UP";
  } catch { return false; }
}

let arrive;
const committed = new Promise(resolveCommit => { arrive = resolveCommit; });
let withheld;
let writes = 0;
const proxy = createServer((req, response) => {
  const cut = req.method === "POST" && req.url === route;
  if (cut) writes++;
  const upstream = request({
    host: "127.0.0.1", port: 18868, method: req.method, path: req.url,
    headers: { ...req.headers, host: "127.0.0.1:18868", connection: "close" },
  }, reply => {
    if (!cut) {
      response.writeHead(reply.statusCode, reply.headers);
      reply.pipe(response);
      return;
    }
    const chunks = [];
    let size = 0;
    reply.on("data", chunk => {
      size += chunk.length;
      if (size > 2 * 1024 * 1024) reply.destroy();
      else chunks.push(chunk);
    });
    reply.on("end", () => {
      let data;
      try { data = JSON.parse(Buffer.concat(chunks)); } catch {}
      withheld = response;
      arrive({http:reply.statusCode, code:data?.code, reachedAt:new Date().toISOString()});
    });
    reply.on("error", () => response.destroy());
  });
  upstream.on("error", () => response.destroy());
  req.pipe(upstream);
});
proxy.listen(proxyPort, "127.0.0.1");
await once(proxy, "listening");
let client;
let resumed;
let down = false;

async function restart() {
  const oldSource = join(root, "mall-023", "source");
  const ps = process.env.AGENTOS_025_PWSH ?? "pwsh.exe";
  const command = join(repo, "lab", "third-party", "macrozheng-mall", "start.ps1");
  const result = await launch(ps, ["-NoProfile", "-File", command, "-HardeningLab",
    "-LabDirectory", lab, "-ArtifactSource", oldSource, "-Action", "Start"],
    process.env, 240000).done;
  await writeFile(join(out, "restart-runtime.txt"), result.stdout + result.stderr, {flag:"wx"});
  assert.equal(result.code,0,"The dedicated Mall stack did not restart");
  assert.ok(await health(18867));
  assert.ok(await health(18868));
  down = false;
  return result.durationMs;
}

try {
  assert.ok((await running()).includes(distro));
  assert.ok(await health(18867)); assert.ok(await health(18868));
  client = await openAdapter(adapter,"studio",scoped);
  const started = client.call("mall.workflow.complete", {run_id:run,idempotency_key:key})
    .then(result => ({result}), error => ({error:error.message}));
  const checkpoint = await Promise.race([
    committed, started.then(() => null), delay(30000,null,{ref:false}),
  ]);
  assert.equal(checkpoint?.code,200,"No committed upstream order reached the controlled checkpoint");
  const inFlight = await readJson(journalPath(fixture));
  assert.equal(inFlight.state,"RUNNING");
  assert.equal(inFlight.phase,"creating_order");
  assert.equal(inFlight.evidence.order_id,undefined);
  await writeJson(join(out,"before-stop-journal.json"),inFlight);
  // Limit termination to the explicitly provisioned release-specific laboratory.
  const beforeStop = performance.now();
  const terminate = await launch(wsl, ["--terminate",distro], {...process.env,WSL_UTF8:"1"}).done;
  assert.equal(terminate.code,0,"The dedicated WSL terminate request failed");
  down = true;
  const afterStop = await running();
  assert.ok(!afterStop.includes(distro),"The dedicated WSL distro was still running");
  assert.equal(await health(18867),false);
  assert.equal(await health(18868),false);
  const stopMs = Math.round(performance.now() - beforeStop);
  await writeJson(join(out,"wsl-stop.json"),{distro,elapsedMs:stopMs,checkpoint,afterStop,servicesUnavailable:true});
  withheld?.destroy();
  const interruption = await started;
  await writeJson(join(out,"interrupted-call.json"),interruption);
  const preserved = await readJson(journalPath(fixture));
  assert.equal(preserved.state,"UNKNOWN");
  await writeJson(join(out,"after-stop-journal.json"),preserved);
  const recoveryMs = await restart();
  assert.ok((await running()).includes(distro));
  // Reuse the same actor and journal. The local proxy now forwards only readback.
  resumed = await openAdapter(adapter,"studio",scoped);
  const recon = await resumed.call("mall.operation.reconcile",{idempotency_key:key});
  assert.equal(recon.code,"needs_manual_action",recon.message);
  assert.equal(recon.result.state,"NEEDS_MANUAL_ACTION");
  const values = recon.result.evidence;
  await writeJson(join(out,"reconciliation.json"),recon);
  const replay = await resumed.call("mall.workflow.complete",{run_id:run,idempotency_key:key});
  assert.equal(replay.replayed,true);
  assert.equal(replay.result.state,"NEEDS_MANUAL_ACTION");
  assert.equal(writes,1);
  await writeJson(join(out,"same-key-replay.json"),replay);
  const sql = await sqlSnapshot(run,{
    sku:values.sku, customer_username:values.customer_username,
    order_sn:values.order_sn, product_sn:values.product_sn,
    initial_stock:50,quantity:2,unit_price:"19.90",
  },join(out,"sql-unpaid.json"),"unpaid");
  await writeJson(join(out,"lifecycle.json"),{
    distro, run, stopMs, recoveryMs, confirmedStopped:true, confirmedRunning:true,
    stockChecks:sql.checks.length, upstreamOrderWrites:writes, outcome:recon.result.state,
    journalBeforeSha256:sha(await readFile(join(out,"before-stop-journal.json"))),
  });
  console.log(JSON.stringify({distro,run,stopMs,recoveryMs,writes,state:recon.result.state}));
} finally {
  withheld?.destroy();
  client?.close(); resumed?.close();
  proxy.closeAllConnections(); proxy.close();
  if (down) await restart();
}
