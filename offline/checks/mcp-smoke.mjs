import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";

const [exe, operationId, mode, version] = process.argv.slice(2);
assert.ok(exe && operationId && ["write", "read"].includes(mode) && version);
const child = spawn(exe, ["mcp", "stdio"], {
  stdio: ["pipe", "pipe", "inherit"],
  windowsHide: true,
});
const exited = once(child, "exit");
const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
const timer = setTimeout(() => {
  child.kill();
  process.exitCode = 2;
}, 45000);
let seq = 0;
function send(msg) {
  child.stdin.write(JSON.stringify({ jsonrpc: "2.0", ...msg }) + "\n");
}
async function request(method, params) {
  const id = ++seq;
  send({ id, method, params });
  for (;;) {
    const next = await lines.next();
    assert.ok(!next.done, "bridge closed before response");
    const msg = JSON.parse(next.value);
    if (msg.id === undefined) continue;
    assert.equal(msg.id, id);
    assert.ok(!msg.error, JSON.stringify(msg.error));
    return msg.result;
  }
}
async function call(name, args) {
  const r = await request("tools/call", { name, arguments: args });
  return r.structuredContent ?? JSON.parse(r.content[0].text);
}
try {
  const init = await request("initialize", {
    protocolVersion: "2025-11-25",
    capabilities: {},
    clientInfo: { name: "agentos-offline-acceptance", version: "1" },
  });
  send({ method: "notifications/initialized" });
  const list = await request("tools/list", {});
  const tools = list.tools.map((t) => t.name).sort();
  assert.deepEqual(tools, ["journal.append", "journal.read", "runtime.health"]);
  const health = await call("runtime.health", {});
  assert.equal(health.result.version, version);
  assert.ok(health.result.uid > 0);
  const note = "离线升级回滚验收";
  if (mode === "write") {
    const args = { operation_id: operationId, note };
    const first = await call("journal.append", args);
    assert.equal(first.ok, true);
    assert.deepEqual(await call("journal.append", args), first);
    assert.equal(
      (await call("journal.append", { ...args, note: "conflict" })).code,
      "operation_conflict",
    );
  }
  const read = await call("journal.read", { operation_id: operationId });
  assert.equal(read.result.note, note);
  console.log(
    JSON.stringify({
      protocol: init.protocolVersion,
      tools,
      health: health.result,
      record: read.result,
      mode,
    }),
  );
} finally {
  child.stdin.end();
  try {
    const [code] = await exited;
    assert.equal(code, 0);
  } finally {
    clearTimeout(timer);
  }
}
