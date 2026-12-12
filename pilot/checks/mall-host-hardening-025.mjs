// Actual signed 0.2.5 Gateway with native clients, independent SQL, and owned-process restart.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createConnection } from "node:net";
import { basename, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import { fileURLToPath } from "node:url";
import { gatewayState, id, launch, operation, outDir, readJson, root, sha, sqlSnapshot, writeJson } from "./mall-025-client.mjs";

const { values: options } = parseArgs({options: {
  gateway: {type:"string"}, codex: {type:"string"}, modules: {type:"string"}, out: {type:"string"},
  "gates-only": {type:"boolean"},
}});
assert.ok(options.gateway && options.out && (options["gates-only"] || options.codex && options.modules));
const gateway = resolve(options.gateway);
assert.equal(basename(gateway).toLowerCase(), "agentos-pilotd.exe");
const lifecycle = await readJson(join(root, "release-025-build", "wsl-lifecycle", "lifecycle.json"));
assert.ok(lifecycle.distro === "AgentOS-Mall-Hardening-025" &&
  lifecycle.confirmedStopped === true && lifecycle.confirmedRunning === true &&
  lifecycle.upstreamOrderWrites === 1 && lifecycle.stockChecks > 0,
  "Complete exclusive WSL lifecycle validation first");
const out = await outDir(options.out);
const profile = "mall-hardening-025";
const env = { ...process.env, AGENTOS_GATEWAY_PROFILE: profile };
const hosts = ["codex", "deepseek"];
const script = name => fileURLToPath(new URL(name, import.meta.url));
const results = [];
let processHandle;

function listener() {
  return new Promise(resolve => {
    const connection = createConnection({host:"127.0.0.1", port:18767});
    const timer = setTimeout(() => {connection.destroy(); resolve(false);}, 1000);
    connection.once("connect", () => {clearTimeout(timer); connection.destroy(); resolve(true);});
    connection.once("error", () => {clearTimeout(timer); resolve(false);});
  });
}

async function cli(argv, deadline = 95000) {
  return await launch(gateway, argv, env, deadline).done;
}
function parsed(result, stage) {
  assert.equal(result.code, 0, stage);
  return JSON.parse(result.stdout);
}
async function call(actor, tool, args) {
  const started = performance.now();
  const reply = await cli(["with-host", actor, process.execPath, script("mall-campaign-call.mjs"),
    actor, tool, JSON.stringify(args)]);
  return { actor, tool, args, response: JSON.parse(reply.stdout), exitCode: reply.code,
    durationMs: Math.round(performance.now() - started) };
}

async function ready() {
  for(let attempt = 0; attempt < 65; attempt++) {
    if (processHandle.child.exitCode !== null || processHandle.child.signalCode !== null) {
      throw Error("Owned Gateway exited before the readiness check");
    }
    if (await listener()) {
      const health = await call("codex","runtime.health",{});
      const data = health.response.result;
      assert.equal(data?.profile, profile);
      assert.equal(data?.version, "0.2.5");
      assert.equal(data?.acpRegistered, true);
      return {pid:processHandle.child.pid, ...health};
    }
    await delay(200);
  }
  throw Error("Owned Gateway did not become ready");
}

async function start() {
  assert.ok(!await listener(), "Port 18767 already belongs to another process");
  processHandle = launch(gateway, ["serve"], env, 8 * 60_000);
  return await ready();
}

async function stop() {
  if (!processHandle) return null;
  const running = processHandle;
  processHandle = undefined;
  const pid = running.child.pid;
  if (running.child.exitCode === null && running.child.signalCode === null) running.child.kill();
  const ended = await running.done;
  for(let attempt = 0; attempt < 20 && await listener(); attempt++) await delay(200);
  assert.ok(!await listener(), "Dedicated port remains in use after the owned Gateway stopped");
  return {pid, signal:ended.signal, exitCode:ended.code};
}

async function native(actor, clientProfile) {
  const run = id(actor === "codex" ? "SIGN-C" : "SIGN-D");
  const nativeArgs = [script("mall-" + actor + ".mjs"), "--profile", clientProfile,
    "--hardening-025", "true", "--run-id", run, "--idempotency-key", run, "--out", out];
  const child = actor === "codex"
    ? await cli(["with-host", actor, process.execPath, ...nativeArgs, "--codex", options.codex])
    : await launch(process.execPath, [...nativeArgs, "--modules", options.modules], env, 95_000).done;
  const receiptPath = join(out, actor + "-" + run + ".json");
  const receipt = await readJson(receiptPath).catch(() => null);
  await writeJson(join(out, actor + "-runner.json"), { exitCode: child.code, elapsedMs: child.durationMs,
    receipt: receiptPath.split(/[\\/]/u).at(-1), code: receipt?.code ?? null });
  assert.equal(child.code, 0, actor + " native tool call failed; inspect its receipt and sanitized runner output");
  assert.equal(receipt.state, "SUCCEEDED");
  assert.equal(receipt.replay?.sameOrder, true);
  assert.equal(receipt.gateway?.profile, profile);
  assert.equal(receipt.acp?.version, "0.2.5");
  const journal = await readJson(join(gatewayState, "operations", "operation-" + operation(actor, run) + ".json"));
  assert.equal(journal.state, "SUCCEEDED");
  assert.ok(journal.events.every((event, index) => event.sequence === index + 1));
  assert.deepEqual(journal.events.map(event => event.kind).filter(phase => [
    "order_created", "payment_simulated", "shipment_readback", "receipt_confirmed", "completed",
  ].includes(phase)), ["order_created", "payment_simulated", "shipment_readback", "receipt_confirmed", "completed"]);
  await writeJson(join(out, actor + "-journal.json"), journal);
  return { actor, run, order:journal.value, receipt };
}

async function gateTransitions() {
  const current = await readJson(join(gatewayState, "qualified-acp", "registry.json"));
  assert.match(current.active, /^[a-f0-9]{64}$/u);
  const initial = await start();
  const expectBuiltin = ["acp.list", "runtime.health"];
  const expectActive = [...expectBuiltin, "mall.admin.order.get", "mall.operation.get",
    "mall.operation.reconcile", "mall.workflow.complete"].sort();
  const original = await call("codex", "tools.list", {});
  assert.deepEqual(original.response.result?.names, expectActive);
  await writeJson(join(out, "before-disable-tools-list.json"), original);
  let disabled = false;
  let disable;
  let restored;
  try {
    disable = parsed(await cli(["mall-acp-disable"]), "Could not disable isolated package");
    disabled = true;
    assert.equal(disable.state, "DISABLED");
    assert.equal(disable.registry.active, null);
    assert.equal(disable.registry.previous, current.active);
    await writeJson(join(out, "disable-receipt.json"), {state:disable.state, registry:disable.registry});
    for (const host of hosts) {
      const list = await call(host, "tools.list", {});
      assert.deepEqual(list.response.result?.names, expectBuiltin);
      await writeJson(join(out, host + "-disabled-tools-list.json"), list);
    }
  } finally {
    if (disabled) {
      restored = parsed(await cli(["mall-acp-rollback"]), "Could not restore prior approved package");
      assert.equal(restored.state, "ACTIVE");
      assert.equal(restored.registry.active, current.active);
      await writeJson(join(out,"rollback-receipt.json"), {state:restored.state, registry:restored.registry});
    }
  }
  for (const host of hosts) {
    const list = await call(host, "tools.list", {});
    assert.deepEqual(list.response.result?.names, expectActive);
    await writeJson(join(out, host + "-restored-tools-list.json"), list);
  }
  const result = { pass:true, profile, pid:initial.pid, removedOnDisable:4, restoredOnRollback:4,
    finalApprovedPackage:restored.registry.active };
  await writeJson(join(out, "live-activation-transitions.json"), result);
  console.log(JSON.stringify(result));
}

if (options["gates-only"]) {
  try { await gateTransitions(); } finally { await stop(); }
} else {
try {
  for (const host of hosts) {
    parsed(await cli(["permission",host,"enable"]), "Cannot enable isolated Host " + host);
  }
  const first = await start();
  await writeJson(join(out,"gateway-first-ready.json"), first);
  const profiles = {};
  for (const host of hosts) {
    profiles[host] = parsed(await cli(["profile",host,"apply"]), "Could not create isolated Host profile").path;
  }
  // The test jobs share the signed contract while using different order identities.
  const initial = await Promise.allSettled(hosts.map(host => native(host, profiles[host])));
  for(const outcome of initial) {
    if (outcome.status === "rejected") throw outcome.reason;
    const row = outcome.value;
    const sql = await sqlSnapshot(row.run, row.order, join(out,row.actor + "-sql-before-restart.json"));
    assert.equal(sql.rows.duplicate_probe[0].order_count, 1);
    assert.equal(sql.rows.history.filter(entry => entry.status === 2).length, 1);
    assert.equal(sql.rows.product[0].stock, 48);
    row.checks = sql.checks.length;
    row.databaseContainer = sql.isolation.container;
    const other = hosts.find(host => host !== row.actor);
    const denied = await call(other, "mall.operation.get", {idempotency_key:row.run});
    assert.equal(denied.response.ok, false);
    assert.equal(denied.response.result, undefined);
    assert.equal(denied.exitCode, 0, "Cross-Host check must reach authenticated Adapter");
    await writeJson(join(out,row.actor + "-other-host-denied.json"),denied);
    results.push(row);
  }
  assert.equal(results.length,2);
  assert.notEqual(results[0].order.order_sn, results[1].order.order_sn);
  assert.equal(JSON.stringify(results[0].receipt.acp),JSON.stringify(results[1].receipt.acp));
  const sharedTools = ["runtime.health", "acp.list", "mall.workflow.complete", "mall.operation.get"];
  for(const name of sharedTools) {
    const digests = results.map(row => row.receipt.tools.find(tool => tool.name === name)?.inputSchemaSha256);
    assert.match(digests[0],/^[0-9a-f]{64}$/u);
    assert.equal(digests[0],digests[1]);
  }

  const startTime = performance.now();
  const ended = await stop();
  const second = await start();
  assert.equal(ended.pid, first.pid);
  assert.notEqual(first.pid,second.pid);
  await writeJson(join(out,"gateway-restart.json"), {ended, recovered:second, readyMs: Math.round(performance.now() - startTime)});
  for(const row of results) {
    const restored = await call(row.actor,"mall.operation.get",{idempotency_key:row.run});
    assert.equal(restored.response.result?.value?.order_sn, row.order.order_sn);
    assert.equal(restored.response.result?.state, "SUCCEEDED");
    await writeJson(join(out,row.actor + "-after-restart-read.json"),restored);
    const replay = await call(row.actor,"mall.workflow.complete",{run_id:row.run,idempotency_key:row.run});
    assert.equal(replay.response.ok, true);
    assert.equal(replay.response.replayed, true);
    assert.equal(replay.response.result.order_sn,row.order.order_sn);
    await writeJson(join(out,row.actor + "-after-restart-replay.json"),replay);
    const sql = await sqlSnapshot(row.run,row.order,join(out,row.actor + "-sql-after-restart.json"));
    assert.equal(sql.isolation.container,row.databaseContainer);
    assert.equal(sql.rows.duplicate_probe[0].order_count,1);
    assert.equal(sql.rows.history.filter(entry => entry.status === 2).length,1);
    assert.equal(sql.rows.product[0].stock,48);
    row.recheck = sql.checks.length;
  }
  const report = {pass:true, profile, gatewayBinarySha256:sha(await readFile(gateway)),
    gatewayBeforePid:first.pid, gatewayAfterPid:second.pid, concurrentNativeOrders:2,
    independentChecks: results.reduce((sum,row) => sum + row.checks + row.recheck,0),
    orders: results.map(row => ({actor:row.actor, run:row.run, order:row.order.order_sn,
      beforeChecks:row.checks, afterChecks:row.recheck, nativeWorkflowMs:row.receipt.calls.find(call => call.label === "WORKFLOW")?.ms,
      otherHostDenied:true, originalKeyReplayedAfterRestart:true}))};
  await writeJson(join(out,"signed-native-summary.json"),report);
  console.log(JSON.stringify(report));
} finally { await stop(); }

}
