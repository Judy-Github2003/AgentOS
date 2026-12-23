// A real, isolated adapter death after Mall commits the original unpaid order.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { basename, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { parseArgs } from "node:util";
import { fileURLToPath } from "node:url";

const options = { adapter: { type: "string" }, out: { type: "string" } };
const args = parseArgs({ options }).values;
assert.ok(args.adapter && args.out, "Provide --adapter and a fresh --out.");
const adapter = resolve(args.adapter);
assert.equal(basename(adapter).toLowerCase(), "agentos-mall-adapter.exe");
const out = resolve(args.out);
await mkdir(out);
const root = join(process.env.LOCALAPPDATA, "AgentOS-Discovery-Lab", "mall-hardening-gateway-025");
const config = join(root, "mall-config.json");
const privateConfig = JSON.parse(await readFile(config, "utf8"));
assert.equal(privateConfig.admin_base, "http://127.0.0.1:18867/api/");
assert.equal(privateConfig.store_base, "http://127.0.0.1:18868/api/");
const actor = "studio";
const run = "MALL-025-ADAPTER-" + randomBytes(4).toString("hex");
const key = run;
const hashedOperation = createHash("sha256").update(actor + "\0" + key).digest("hex");
const journal = join(root, "operations", "operation-" + hashedOperation + ".json");
const scopedConfig = join(root, run + ".private.json");
const source = "http://127.0.0.1:18868";
const report = (file, value) => writeFile(join(out, file), JSON.stringify(value, null, 2) + "\n", { flag: "wx" });
const readJournal = () => readFile(journal, "utf8").then(JSON.parse);
let notify;
const held = new Promise(resolve => { notify = resolve; });
let release;
const released = new Promise(resolve => { release = resolve; });
let sequence = 0;
const upstreams = [];
const server = createServer(async (request, response) => {
  try {
    const target = new URL(request.url, source);
    assert.equal(target.origin, source);
    assert.ok(target.pathname.startsWith("/api/") && ["GET", "POST"].includes(request.method));
    const chunks = [];
    let bytes = 0;
    for await (const chunk of request) {
      bytes += chunk.length;
      assert.ok(bytes <= 2 * 1024 * 1024);
      chunks.push(chunk);
    }
    const headers = Object.fromEntries(["authorization", "content-type"]
      .filter(key => request.headers[key]).map(key => [key, request.headers[key]]));
    const upstream = await fetch(target, {
      method: request.method, headers, body: request.method === "POST" ? Buffer.concat(chunks) : undefined,
      redirect: "error", signal: AbortSignal.timeout(9000),
    });
    const payload = Buffer.from(await upstream.arrayBuffer());
    if (request.method === "POST" && target.pathname !== "/api/sso/login") {
      upstreams.push({ sequence: ++sequence, route: target.pathname, status: upstream.status });
    }
    if (request.method === "POST" && target.pathname === "/api/order/generateOrder") {
      const data = JSON.parse(payload.toString("utf8"));
      notify({ at: new Date().toISOString(), status: upstream.status, applicationCode: data.code,
        orderId: data.data?.order?.id, orderNumber: data.data?.order?.orderSn });
      await released;
      response.destroy();
      return;
    }
    response.writeHead(upstream.status, { "content-type": upstream.headers.get("content-type") ?? "application/json" });
    response.end(payload);
  } catch {
    response.destroy();
  }
});

function start(file, input, extraEnv, stdio = ["ignore", "pipe", "pipe"]) {
  const child = spawn(file, input, { windowsHide: true, env: { ...process.env, ...extraEnv }, stdio });
  let stdout = "", stderr = "";
  child.stdout?.setEncoding("utf8").on("data", chunk => { stdout = (stdout + chunk).slice(-1_000_000); });
  child.stderr?.setEncoding("utf8").on("data", chunk => { stderr = (stderr + chunk).slice(-10_000); });
  const done = new Promise((accept, reject) => {
    const timer = setTimeout(() => child.kill(), 120_000);
    child.once("error", error => { clearTimeout(timer); reject(error); });
    child.once("close", (exitCode, signal) => { clearTimeout(timer); accept({ exitCode, signal, stdout, stderr }); });
  });
  return { child, done };
}

function adapterEnv(owner, path = config) {
  return { AGENTOS_MALL_ACTOR: owner, AGENTOS_MALL_WRITE: "1", AGENTOS_MALL_CONFIG: path };
}

async function call(owner, name, input) {
  const { child, done } = start(adapter, ["--stdio"], adapterEnv(owner), ["pipe", "pipe", "pipe"]);
  const lines = createInterface({ input: child.stdout, crlfDelay: Infinity });
  const responses = new Map();
  let next = 0;
  lines.on("line", line => {
    try {
      const message = JSON.parse(line);
      if (responses.has(message.id)) responses.get(message.id)(message);
    } catch { /* An invalid frame cannot be accepted as a reply. */ }
  });
  const send = (method, params) => {
    const id = ++next;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => { responses.delete(id); reject(Error("Adapter MCP reply timed out")); }, 25_000);
      responses.set(id, message => {
        clearTimeout(timer);
        responses.delete(id);
        if (message.error) reject(Error(message.error.message));
        else resolve(message.result);
      });
      child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  };
  try {
    await send("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "mall-recovery-025-fixture", version: "1" } });
    child.stdin.write(JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) + "\n");
    const response = await send("tools/call", { name, arguments: input });
    return response.structuredContent ?? JSON.parse(response.content[0].text);
  } finally {
    child.stdin.end();
    lines.close();
    child.kill();
    await done;
  }
}

try {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const port = server.address().port;
  await writeFile(scopedConfig, JSON.stringify({ ...privateConfig, store_base: "http://127.0.0.1:" + port + "/api/" }), { flag: "wx" });
  const execution = start(adapter, ["--direct-lab", run, key], adapterEnv(actor, scopedConfig));
  let checkpoint;
  let committed;
  try {
    committed = await Promise.race([held, execution.done.then(() => null)]);
    assert.equal(committed?.applicationCode, 200, "Cannot prove Mall accepted the original write.");
    assert.ok(Number.isSafeInteger(committed.orderId) && typeof committed.orderNumber === "string");
    checkpoint = await readJournal();
    assert.equal(checkpoint.actor, actor);
    assert.equal(checkpoint.run_id, run);
    assert.equal(checkpoint.adapter_pid, execution.child.pid);
    assert.equal(checkpoint.phase, "creating_order");
    assert.equal(checkpoint.evidence.order_id, undefined);
    await report("upstream-commit-held.json", { ...committed, pid: execution.child.pid, run, expectedPhase: checkpoint.phase });
    await report("journal-before-death.json", checkpoint);
    assert.ok(execution.child.kill(), "Could not terminate the owned adapter process.");
  } finally { release(); }
  const status = await execution.done;
  assert.notEqual(status.exitCode, 0);
  await report("termination.json", { exitCode: status.exitCode, signal: status.signal, pid: checkpoint.adapter_pid });
  await report("proxy-requests.json", upstreams);
  assert.equal(upstreams.filter(item => item.route === "/api/order/generateOrder").length, 1);
  assert.ok(!upstreams.some(item => item.route === "/api/order/paySuccess"));

  const interrupted = await call(actor, "mall.operation.get", { idempotency_key: key });
  assert.equal(interrupted.result.state, "UNKNOWN");
  await report("operation-after-death.json", interrupted);
  const recovered = await call(actor, "mall.operation.reconcile", { idempotency_key: key });
  const recovery = recovered.result?.evidence?.recovery;
  assert.equal(recovered.code, "needs_manual_action", recovered.message);
  assert.equal(recovered.result.state, "NEEDS_MANUAL_ACTION");
  assert.equal(recovery.disposition, "unpaid_locked_stock");
  assert.equal(recovery.latest_order.order_id, committed.orderId);
  assert.equal(recovery.latest_order.order_sn, committed.orderNumber);
  assert.equal(recovery.latest_order.lock_stock_observed, 2);
  assert.equal(recovery.latest_order.stock_observed, 50);
  assert.equal(recovery.business_write_performed, false);
  await report("reconciliation.json", recovered);
  const replay = await call(actor, "mall.workflow.complete", { run_id: run, idempotency_key: key });
  assert.equal(replay.code, "needs_manual_action");
  assert.equal(replay.replayed, true);
  assert.equal(replay.result.evidence.recovery.latest_order.order_id, committed.orderId);
  await report("idempotent-replay.json", replay);
  const other = await call("deepseek", "mall.operation.get", { idempotency_key: key });
  assert.equal(other.ok, false);
  assert.equal(other.result, undefined);
  await report("cross-host-denied.json", other);
  const history = (await readJournal()).events;
  assert.ok(history.every((event, index) => event.sequence === index + 1));
  assert.deepEqual(history.slice(-3).map(event => event.kind),
    ["creating_order", "interrupted_adapter", "manual_recovery_readback"]);
  const verifier = fileURLToPath(new URL("mall-verify.mjs", import.meta.url));
  const db = join(out, "independent-mysql-unpaid.json");
  const fields = recovery.latest_order;
  const check = await start(process.execPath, [verifier, "--hardening-025", "--phase", "unpaid",
    "--run-id", run, "--sku", fields.sku, "--customer", fields.customer_username,
    "--order-sn", fields.order_sn, "--address-detail", fields.address_detail, "--out", db], {}).done;
  assert.equal(check.exitCode, 0, check.stderr);
  const verified = JSON.parse(await readFile(db, "utf8"));
  assert.equal(verified.ok, true);
  const result = { pass: true, run, order: committed.orderNumber, recoveredState: recovered.result.state,
    sqlChecks: verified.checks.length, actualStock: verified.rows.product[0].stock,
    lockedStock: verified.rows.product[0].lock_stock, upstreamOrderWrites: 1, paymentWrites: 0 };
  await report("recovery-summary.json", result);
  console.log(JSON.stringify(result));
} finally {
  release();
  server.closeAllConnections();
  server.close();
  await rm(scopedConfig, { force: true });
}
