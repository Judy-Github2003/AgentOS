// Fault controller for the dedicated 0.2.4 loopback deployment only.
import assert from "node:assert/strict";
import { once } from "node:events";
import { readFile, rename, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createConnection } from "node:net";
import { basename, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import {
  GATEWAY_STATE, call, campaignStats, execute, journalPath, makeOutput, newRun, readJson,
  success, verifier, verify, writeJson,
} from "./mall-campaign-lib.mjs";

const cfg = parseArgs({ options: {
  gateway: { type: "string" }, out: { type: "string" }, baseline: { type: "string" },
} }).values;
assert.ok(cfg.gateway && cfg.out && cfg.baseline, "Supply --gateway, --out, and --baseline from a passed native campaign");
const baseline = await readJson(cfg.baseline);
assert.equal(baseline.pass, true, "Native campaign did not pass");
cfg.gateway = resolve(cfg.gateway);
assert.equal(basename(cfg.gateway).toLowerCase(), "agentos-pilotd.exe");

const out = await makeOutput(cfg.out);
const configPath = join(GATEWAY_STATE, "mall-config.json");
const configBytes = await readFile(configPath);
const settings = await readJson(configPath);
assert.equal(settings.admin_base, "http://127.0.0.1:18847/api/");
assert.equal(settings.store_base, "http://127.0.0.1:18848/api/");
assert.ok(!await listening(18766), "Stop the previous dedicated Gateway process before starting fault tests");
const actor = "codex";
const cases = [];
const events = [];
const mutations = [];
const observedWrites = new Set([
  "/api/product/create", "/api/product/update/verifyStatus", "/api/product/update/publishStatus",
  "/api/cart/add", "/api/cart/update/quantity", "/api/order/generateOrder", "/api/order/paySuccess",
  "/api/order/update/delivery", "/api/order/confirmReceiveOrder",
]);
const servers = [];
let ownedGateway;
let armed;
let scenarioLabel;
let configured = false;

function listening(port) {
  return new Promise(accept => {
    const connection = createConnection({ host: "127.0.0.1", port });
    connection.once("connect", () => { connection.destroy(); accept(true); });
    connection.once("error", () => accept(false));
  });
}

async function replaceConfig(contents) {
  const temporary = configPath + ".campaign-" + process.pid;
  await writeFile(temporary, contents, { flag: "wx" });
  await rename(temporary, configPath);
}

async function waitGateway() {
  for (let i = 0; i < 50; i++) {
    assert.equal(ownedGateway.child.exitCode, null, "Owned Gateway exited before opening port");
    if (await listening(18766)) {
      const health = await call(cfg.gateway, actor, "runtime.health", {});
      if (health.reply.result?.profile === "mall-reliability-024" &&
        health.reply.result?.version === "0.2.4" && health.reply.result.acpRegistered === true) return;
    }
    await delay(200);
  }
  throw Error("Verified 0.2.4 Gateway did not become ready");
}

async function startGateway() {
  assert.ok(!await listening(18766), "Port already owned by another Gateway");
  ownedGateway = execute(cfg.gateway, ["serve"], 40 * 60 * 1000);
  await waitGateway();
}

async function stopGateway() {
  if (!ownedGateway) return null;
  const { child, done } = ownedGateway;
  ownedGateway = undefined;
  const pid = child.pid;
  if (child.exitCode === null && child.signalCode === null) child.kill();
  await done;
  return pid;
}

async function addProxy(side, port, upstream) {
  const server = createServer(async (request, response) => {
    try {
      const route = new URL(request.url, "http://127.0.0.1:" + upstream);
      const method = request.method;
      assert.equal(route.origin, "http://127.0.0.1:" + upstream);
      assert.ok(route.pathname.startsWith("/api/") && ["GET", "POST"].includes(method));
      const action = armed && armed.matched < armed.maxMatches && armed.side === side &&
        armed.method === method && (armed.route === route.pathname || armed.route.test?.(route.pathname)) ? armed : null;
      if (action) {
        action.matched++;
        action.fired = true;
      }
      const notification = action && { label: action.label, side, method, route: route.pathname, at: new Date().toISOString() };
      if (action?.mode === "drop-before") {
        events.push({ ...notification, upstreamSent: false, callerResponseDropped: true });
        response.destroy();
        return;
      }
      const payload = [];
      for await (const chunk of request) payload.push(chunk);
      const buffer = Buffer.concat(payload);
      assert.ok(buffer.length <= 2 * 1024 * 1024);
      const headers = {};
      for (const key of ["authorization", "content-type"]) if (request.headers[key]) headers[key] = request.headers[key];
      if (scenarioLabel && observedWrites.has(route.pathname)) {
        mutations.push({ label: scenarioLabel, side, method, route: route.pathname, at: new Date().toISOString() });
      }
      const result = await fetch(route, {
        method, headers, body: method === "POST" ? buffer : undefined,
        redirect: "error", signal: AbortSignal.timeout(14000),
      });
      const body = Buffer.from(await result.arrayBuffer());
      if (action) {
        let appCode;
        try { appCode = JSON.parse(body).code; } catch { /* Invalid fixture response is recorded. */ }
        events.push({ ...notification, upstreamSent: true, upstreamStatus: result.status, appCode,
          callerResponseDropped: action.mode !== "hold", upstreamAcknowledged: appCode === 200 });
        if (action.mode === "hold" || action.mode === "callback") await action.hold({ appCode, status: result.status });
        if (action.mode === "drop-after" || action.mode === "callback") {
          response.destroy();
          return;
        }
      }
      response.writeHead(result.status, { "Content-Type": result.headers.get("content-type") ?? "application/json" });
      response.end(body);
    } catch {
      response.destroy();
    }
  });
  server.listen(port, "127.0.0.1");
  await once(server, "listening");
  servers.push(server);
}

const complete = (who, run, key, file) => call(cfg.gateway, who, "mall.workflow.complete", {
  run_id: run, idempotency_key: key,
}, file && join(out, file));
const read = (who, key, file) => call(cfg.gateway, who, "mall.operation.get", {
  idempotency_key: key,
}, file && join(out, file));
const reconcile = (who, key, file) => call(cfg.gateway, who, "mall.operation.reconcile", {
  idempotency_key: key,
}, file && join(out, file));

async function verified(run, label) {
  const operation = await readJson(journalPath(actor, run));
  assert.equal(operation.state, "SUCCEEDED");
  await writeJson(join(out, label + "-journal.json"), operation);
  const db = await verify(run, operation.value, join(out, label + "-db.json"));
  assert.equal(db.ok, true, "Independent SQL checks failed");
  return { order: operation.value.order_sn, databaseChecks: db.checks.length,
    recoveredResponses: operation.recovered_responses ?? [], duplicateOrderCount: db.rows.duplicate_probe[0].order_count - 1,
    unexpectedStock: db.rows.product[0].stock !== operation.value.stock_initial - operation.value.quantity,
    shipmentEvents: db.rows.history.filter(row => row.status === 2).length };
}

async function scenario(label, task) {
  const at = performance.now();
  scenarioLabel = label;
  let item;
  try { item = { label, passed: true, ...await task() }; }
  catch (error) { item = { label, passed: false, failure: error.message }; }
  finally { armed = undefined; scenarioLabel = undefined; }
  item.elapsedMs = Math.round(performance.now() - at);
  cases.push(item);
  await writeJson(join(out, label + "-outcome.json"), item);
  console.log(JSON.stringify(item));
}

function arm(label, side, route, mode = "drop-after") {
  armed = { label, side, route, method: "POST", mode, fired: false, matched: 0, maxMatches: 1 };
  return armed;
}

async function recoveryFault({ label, side, route, recovered }) {
  await scenario(label, async () => {
    const injection = arm(label, side, route);
    const run = newRun("FAULT");
    const attempted = await complete(actor, run, run, label + "-call.json");
    assert.ok(injection.fired && events.at(-1)?.upstreamAcknowledged, "Fault did not intercept a committed upstream reply");
    assert.equal(attempted.reply.ok, true, attempted.reply.message);
    const replay = await complete(actor, run, run, label + "-replay.json");
    assert.equal(replay.reply.replayed, true);
    assert.equal(replay.reply.result.order_sn, attempted.reply.result.order_sn);
    const attempts = mutations.filter(item => item.label === label && item.route === route);
    assert.equal(attempts.length, 1, "Unexpected upstream retransmission");
    const confirmed = await verified(run, label);
    assert.ok(confirmed.recoveredResponses.includes(recovered), "Adapter did not use observed readback");
    return { runId: run, ...confirmed, recoveryMs: attempted.durationMs, toolCalls: 2 };
  });
}

function labDocker(args, timeout, input) {
  const wsl = join(process.env.SystemRoot ?? "C:/Windows", "System32", "wsl.exe");
  return execute(wsl, ["--distribution", "AgentOS-Mall-Reliability-024", "--user", "root",
    "--exec", "docker", "--host=unix:///run/agentos-mall/docker.sock", "--config=/run/agentos-mall/docker-cli", ...args], timeout, input);
}

async function containerId(service) {
  const selected = await labDocker(["ps", "--no-trunc", "--format", "{{.ID}}",
    "--filter", "label=com.docker.compose.project=agentos-mall-reliability-024",
    "--filter", "label=com.docker.compose.service=" + service]).done;
  assert.equal(selected.code, 0);
  const id = selected.stdout.trim();
  assert.match(id, /^[a-f0-9]{64}$/);
  return id;
}

async function runtimeRestart() {
  const id = await containerId("mall-portal");
  const restarted = await labDocker(["restart", id], 40000).done;
  assert.equal(restarted.code, 0, "Dedicated portal restart failed");
  assert.equal(restarted.stdout.trim(), id);
  for (let attempt = 0; attempt < 80; attempt++) {
    try {
      const reply = await fetch("http://127.0.0.1:18848/api/actuator/health", { signal: AbortSignal.timeout(1500) });
      if (reply.ok && (await reply.json()).status === "UP") return id;
    } catch { /* Service is starting. */ }
    await delay(500);
  }
  throw Error("Dedicated portal did not become healthy after restart");
}

async function partialProbe(run, label) {
  const id = await containerId("mysql");
  const sku = "CONVERT(X'" + Buffer.from("AGENTOS-MALL-" + run).toString("hex") + "' USING utf8mb4)";
  const sql = "SELECT CURRENT_USER(); SHOW GRANTS;\n" +
    "START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY;\n" +
    "SELECT JSON_OBJECT('products',(SELECT COUNT(*) FROM pms_product WHERE BINARY product_sn=BINARY " + sku +
    "),'orders',(SELECT COUNT(DISTINCT order_id) FROM oms_order_item WHERE BINARY product_sn=BINARY " + sku +
    "),'shipmentEvents',(SELECT COUNT(*) FROM oms_order_operate_history WHERE order_status=2 AND order_id IN " +
    "(SELECT order_id FROM oms_order_item WHERE BINARY product_sn=BINARY " + sku + ")));\nROLLBACK;\n";
  const raw = await labDocker(["exec", "-i", id, "mysql", "--defaults-extra-file=/run/mall-audit.cnf",
    "--skip-auto-rehash", "--batch", "--raw", "--skip-column-names", "--database=mall"], 30000, sql).done;
  assert.equal(raw.code, 0, "Read-only partial SQL verification failed");
  const [principal, ...rows] = raw.stdout.trim().split(/\r?\n/);
  assert.equal(principal, "mall_audit@%");
  assert.equal(rows.length, 3);
  const snapshot = JSON.parse(rows.pop());
  assert.deepEqual(rows.map(value => value.replaceAll(String.fromCharCode(96), "'")).sort(), [
    "GRANT SELECT ON 'mall'.* TO 'mall_audit'@'%'", "GRANT USAGE ON *.* TO 'mall_audit'@'%'",
  ]);
  await writeJson(join(out, label + "-partial-db.json"), { principal, container: id, runId: run, snapshot });
  return snapshot;
}

async function stopOwnedAdapter(pid) {
  assert.ok(Number.isInteger(pid) && pid > 0);
  const shell = join(process.env.SystemRoot ?? "C:/Windows", "System32", "WindowsPowerShell/v1.0/powershell.exe");
  const inspect = "Get-CimInstance Win32_Process -Filter 'ProcessId=" + pid +
    "' | Select-Object ProcessId,ParentProcessId,ExecutablePath | ConvertTo-Json -Compress";
  const owner = success(await execute(shell, ["-NoProfile", "-NonInteractive", "-Command", inspect], 12000).done,
    "Could not verify ownership of the fixture's adapter process");
  assert.equal(owner.ProcessId, pid);
  assert.equal(owner.ParentProcessId, ownedGateway.child.pid);
  assert.equal(resolve(owner.ExecutablePath).toLowerCase(), resolve(cfg.gateway, "..", "agentos-mall-adapter.exe").toLowerCase());
  process.kill(pid);
}

function holdCallback(injection) {
  let arrive, release;
  const arrived = new Promise(resolve => { arrive = resolve; });
  const held = new Promise(resolve => { release = resolve; });
  injection.hold = observation => { arrive(observation); return held; };
  return { arrived, release };
}

async function afterReceiptRestart(label, restart) {
  await scenario(label, async () => {
    const run = newRun("RESTART");
    const injection = arm(label, "store", "/api/order/confirmReceiveOrder", "callback");
    const { arrived, release } = holdCallback(injection);
    const attempted = complete(actor, run, run, label + "-call.json");
    let restartTime;
    let details;
    try {
      const intercepted = await Promise.race([arrived, attempted.then(() => null)]);
      assert.equal(intercepted?.appCode, 200, "Did not reach the committed replica response");
      restartTime = performance.now();
      details = await restart();
    } finally { release(); }
    const initial = await attempted;
    const inspected = await read(actor, run, label + "-read.json");
    assert.ok(["UNKNOWN", "SUCCEEDED"].includes(inspected.reply.result?.state), "Adapter journal could not be read after restart");
    const settled = await reconcile(actor, run, label + "-reconcile.json");
    assert.equal(settled.reply.ok, true, settled.reply.message);
    const recoveryMs = Math.round(performance.now() - restartTime);
    const replay = await complete(actor, run, run, label + "-replay.json");
    assert.equal(replay.reply.replayed, true);
    assert.equal(replay.reply.result.order_sn, settled.reply.result.order_sn);
    const confirmed = await verified(run, label);
    return { runId: run, ...confirmed, restart: details, initialSuccess: initial.reply.ok,
      stateAfterRestart: inspected.reply.result.state, reconciled: settled.reply.result.reconciled === true,
      recoveryMs, toolCalls: 4 };
  });
}

try {
  await addProxy("admin", 18857, 18847);
  await addProxy("store", 18858, 18848);
  await replaceConfig(JSON.stringify({
    ...settings, admin_base: "http://127.0.0.1:18857/api/", store_base: "http://127.0.0.1:18858/api/",
  }));
  configured = true;
  await startGateway();
  for (const who of [actor, "deepseek"]) success(await execute(cfg.gateway, ["permission", who, "enable"]).done, "Could not authorize fixture host");

  await scenario("before-product-write", async () => {
    const lost = arm("before-product-write", "admin", "/api/product/create", "drop-before");
    const run = newRun("NO-WRITE");
    const interrupted = await complete(actor, run, run, "before-product-write-call.json");
    assert.ok(lost.fired && interrupted.reply.code === "unknown_outcome");
    const inspected = await read(actor, run, "before-product-write-read.json");
    assert.equal(inspected.reply.result.state, "UNKNOWN");
    const checked = await reconcile(actor, run, "before-product-write-reconcile.json");
    assert.equal(checked.reply.code, "unknown_outcome");
    const replay = await complete(actor, run, run, "before-product-write-replay.json");
    assert.equal(replay.reply.result.state, "UNKNOWN");
    assert.equal(replay.reply.replayed, true);
    const snapshot = await partialProbe(run, "before-product-write");
    assert.deepEqual(snapshot, { products: 0, orders: 0, shipmentEvents: 0 });
    return { runId: run, state: "UNKNOWN", upstreamWriteSent: false, snapshot, toolCalls: 4 };
  });

  for (const [label, side, route, recovered] of [
    ["lost-product-create", "admin", "/api/product/create", "product_create"],
    ["lost-product-approval", "admin", "/api/product/update/verifyStatus", "product_approval"],
    ["lost-product-publication", "admin", "/api/product/update/publishStatus", "product_publication"],
    ["lost-cart-add", "store", "/api/cart/add", "cart_add"],
    ["lost-order-create", "store", "/api/order/generateOrder", "order_create"],
    ["lost-payment", "store", "/api/order/paySuccess", "simulated_payment"],
    ["lost-shipment", "admin", "/api/order/update/delivery", "shipment"],
    ["lost-receipt", "store", "/api/order/confirmReceiveOrder", "receipt"],
  ]) {
    await recoveryFault({ label, side, route, recovered });
  }

  await scenario("adapter-process-before-journal-commit", async () => {
    const label = "adapter-process-before-journal-commit";
    const run = newRun("ADAPTER-STOP");
    const fault = arm(label, "store", "/api/order/generateOrder", "callback");
    const { arrived, release } = holdCallback(fault);
    const started = complete(actor, run, run, label + "-call.json");
    let adapterPid;
    try {
      const upstream = await Promise.race([arrived, started.then(() => null)]);
      assert.equal(upstream?.appCode, 200);
      const journal = await readJson(journalPath(actor, run));
      assert.equal(journal.phase, "creating_order");
      assert.equal(journal.evidence.order_id, undefined);
      adapterPid = journal.adapter_pid;
      await stopOwnedAdapter(adapterPid);
    } finally { release(); }
    await started;
    const unknown = await read(actor, run, label + "-read.json");
    assert.equal(unknown.reply.result.state, "UNKNOWN");
    const recovered = await reconcile(actor, run, label + "-reconcile.json");
    assert.equal(recovered.reply.result.state, "UNKNOWN");
    assert.ok(Number.isSafeInteger(recovered.reply.result.evidence.order_id));
    assert.equal(recovered.reply.result.evidence.observed_order_status, 0);
    const replay = await complete(actor, run, run, label + "-replay.json");
    assert.equal(replay.reply.replayed, true);
    const snapshot = await partialProbe(run, label);
    assert.deepEqual(snapshot, { products: 1, orders: 1, shipmentEvents: 0 });
    return { runId: run, adapterPid, state: "UNKNOWN", recoverableOrderId: recovered.reply.result.evidence.order_id,
      snapshot, toolCalls: 4 };
  });

  await scenario("interrupted-independent-verification", async () => {
    const label = "interrupted-independent-verification";
    const run = newRun("VERIFY");
    const completed = await complete(actor, run, run, label + "-call.json");
    assert.equal(completed.reply.ok, true, completed.reply.message);
    const fixture = verifier(run, completed.reply.result, join(out, label + "-abandoned.json"));
    const pid = fixture.child.pid;
    fixture.child.kill();
    const stopped = await fixture.done;
    assert.notEqual(stopped.code, 0, "Verifier finished before the interruption could be injected");
    const replay = await complete(actor, run, run, label + "-replay.json");
    assert.equal(replay.reply.replayed, true);
    return { runId: run, interruptedVerifierPid: pid, ...await verified(run, label), toolCalls: 2 };
  });

  await scenario("same-key-concurrent-and-host-ownership", async () => {
    const label = "same-key-concurrent-and-host-ownership";
    const run = newRun("CONTEND");
    const gate = arm(label, "admin", "/api/product/create", "hold");
    let letGo;
    const stable = new Promise(resolve => { letGo = resolve; });
    let arrived;
    const atGate = new Promise(resolve => { arrived = resolve; });
    gate.hold = () => { arrived(); return stable; };
    const first = complete(actor, run, run, label + "-first.json");
    try {
      assert.equal(await Promise.race([atGate.then(() => true), first.then(() => false)]), true);
      const duplicate = await complete(actor, run, run, label + "-parallel.json");
      assert.match(duplicate.reply.message ?? "", /operation_busy/);
      const foreign = await complete("deepseek", run, run, label + "-foreign.json");
      assert.match(foreign.reply.message ?? "", /run_conflict/);
      const privateRead = await read("deepseek", run, label + "-foreign-read.json");
      assert.equal(privateRead.reply.ok, false);
    } finally { letGo(); }
    const confirmed = await first;
    assert.equal(confirmed.reply.ok, true, confirmed.reply.message);
    const conflict = await complete(actor, newRun("DIFFERENT"), run, label + "-changed-run.json");
    assert.match(conflict.reply.message ?? "", /idempotency_conflict/);
    return { runId: run, ...await verified(run, label), toolCalls: 5 };
  });

  await scenario("different-keys-overlap", async () => {
    const label = "different-keys-overlap";
    const runs = [newRun("OVERLAP-A"), newRun("OVERLAP-B")];
    const fault = arm(label, "admin", "/api/product/create", "hold");
    fault.maxMatches = 2;
    let detached, bothCommitted;
    const stable = new Promise(resolve => { detached = resolve; });
    const simultaneous = new Promise(resolve => { bothCommitted = resolve; });
    let waiting = 0;
    fault.hold = ({ appCode }) => {
      if (appCode === 200 && ++waiting === 2) bothCommitted(true);
      return stable;
    };
    const attempts = Promise.all(runs.map((run, index) => complete(actor, run, run, label + "-" + index + ".json")));
    try {
      assert.equal(await Promise.race([simultaneous, attempts.then(() => false)]), true,
        "Both independent writes did not reach their readback barrier together");
    } finally { detached(); }
    const replies = await attempts;
    assert.ok(replies.every(value => value.reply.ok));
    assert.notEqual(replies[0].reply.result.order_sn, replies[1].reply.result.order_sn);
    const checks = await Promise.all(runs.map((run, i) => verified(run, label + "-" + i)));
    return { runs, simultaneousProductWrites: waiting, checks, toolCalls: 2 };
  });

  await afterReceiptRestart("gateway-process-restart", async () => {
    const before = await stopGateway();
    await startGateway();
    const after = ownedGateway.child.pid;
    assert.notEqual(before, after);
    return { gatewayPidBefore: before, gatewayPidAfter: after };
  });
  await afterReceiptRestart("portal-runtime-restart", async () => ({ container: await runtimeRestart() }));
} finally {
  await stopGateway();
  if (configured) await replaceConfig(configBytes);
  for (const server of servers) {
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
  }
  await writeJson(join(out, "proxy-events.json"), events);
  await writeJson(join(out, "mutation-trace.json"), mutations);
  await writeJson(join(out, "fault-campaign.json"), {
    passed: cases.every(item => item.passed), cases,
    recoveredCallLatency: campaignStats(cases.filter(item => item.label.startsWith("lost-")), null, item => item.recoveryMs),
    restartToReconciliation: campaignStats(cases.filter(item => item.label.endsWith("-restart")), null, item => item.recoveryMs),
  });
}
if (cases.some(item => !item.passed)) process.exitCode = 1;
