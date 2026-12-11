import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { readFile, writeFile, mkdir } from "node:fs/promises";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

const [codex, home, fixtures, out] = process.argv.slice(2);
const inputs = JSON.parse(await readFile(fixtures, "utf8"));
const c = spawn(codex, ["app-server", "--listen", "stdio://"], {
  cwd: home,
  env: { ...process.env, CODEX_HOME: home },
  stdio: ["pipe", "pipe", "inherit"],
  windowsHide: true,
});
let id = 0;
const pending = new Map();
createInterface({ input: c.stdout }).on("line", (l) => {
  const r = JSON.parse(l);
  if (!pending.has(r.id)) return;
  const p = pending.get(r.id);
  pending.delete(r.id);
  if (r.error) p.reject(Error(JSON.stringify(r.error)));
  else p.resolve(r.result);
});
function request(method, params) {
  const n = ++id;
  const promise = new Promise((resolve, reject) =>
    pending.set(n, { resolve, reject }),
  );
  c.stdin.write(JSON.stringify({ id: n, method, params }) + "\n");
  return promise;
}
const timer = setTimeout(() => {
  c.kill();
  process.exit(2);
}, 180000);
try {
  const init = await request("initialize", {
    clientInfo: { name: "agentos-pilot", version: "0.2.0" },
    capabilities: { experimentalApi: true },
  });
  c.stdin.write('{"method":"initialized"}\n');
  const { thread } = await request("thread/start", {
    cwd: home,
    ephemeral: true,
    approvalPolicy: "never",
    sandbox: "read-only",
  });
  const status = await request("mcpServerStatus/list", {
    serverName: "agentos",
    threadId: thread.id,
  });
  const listed = status.data.find((x) => x.name === "agentos");
  assert.ok(listed, JSON.stringify(status));
  const tools = Array.isArray(listed.tools)
    ? listed.tools.map((x) => x.name)
    : Object.keys(listed.tools);
  assert.ok(tools.includes("runtime.health"), JSON.stringify(tools));
  assert.ok(tools.includes("task.start"), JSON.stringify(tools));
  const call = async (tool, args = {}) => {
    const result = await request("mcpServer/tool/call", {
      threadId: thread.id,
      server: "agentos",
      tool,
      arguments: args,
    });
    return result.structuredContent ?? JSON.parse(result.content[0].text);
  };
  const health = await call("runtime.health");
  assert.equal(health.result.version, "0.2.0");
  const acps = await call("acp.list");
  assert.equal(acps.result.length, 2);
  const req = inputs.odoo;
  const startTime = performance.now();
  const [start, duplicate] = await Promise.all([
    call("task.start", req),
    call("task.start", req),
  ]);
  const acceptedMs = Math.round(performance.now() - startTime);
  assert.equal(start.ok, true, JSON.stringify(start));
  assert.equal(start.result.task_id, duplicate.result.task_id);
  const changed = await call("task.start", {
    ...req,
    input: { ...req.input, expected_total: req.input.expected_total + 1 },
  });
  assert.equal(changed.code, "idempotency_conflict");
  const tid = start.result.task_id;
  let r;
  for (let i = 0; i < 70; i++) {
    r = await call("task.status", { task_id: tid });
    if (
      ["FAILED", "UNKNOWN", "SUCCEEDED", "CANCELLED"].includes(r.result.state)
    )
      break;
    await sleep(600);
  }
  const events = await call("task.events", { task_id: tid });
  const receipt = {
    host: "codex app-server",
    version: init.userAgent,
    tools,
    health,
    acps,
    task: r.result,
    events: events.result,
    acceptedMs,
    lifecycle_ms: Math.round(performance.now() - startTime),
    duplicate_task_id: duplicate.result.task_id,
    changed_payload: changed.code,
  };
  await mkdir(out, { recursive: true });
  await writeFile(
    join(out, "codex.json"),
    JSON.stringify(receipt, null, 2) + "\n",
  );
  console.log(
    JSON.stringify({ task: receipt.task, events: receipt.events, acceptedMs }),
  );
  assert.equal(r.result.state, "SUCCEEDED", JSON.stringify(r));
} finally {
  clearTimeout(timer);
  c.stdin.end();
  c.kill();
}
