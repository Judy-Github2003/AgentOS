import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFile, writeFile } from "node:fs/promises";
import { setTimeout as sleep } from "node:timers/promises";
import { join } from "node:path";

const [daemon, cli, update, fixtures, out] = process.argv.slice(2);
const input = JSON.parse(await readFile(fixtures, "utf8")).odoo;
function run(exe, ...args) {
  const p = spawnSync(exe, args, {
    encoding: "utf8",
    windowsHide: true,
    timeout: 60000,
  });
  if (p.status !== 0)
    throw Error(p.stderr || p.error?.message || "process failed");
  return p.stdout.trim();
}
const runtime = (action, ...args) =>
  JSON.parse(run(cli, "runtime", action, ...args));
const call = (tool, args = {}) =>
  JSON.parse(
    run(
      daemon,
      "client",
      JSON.stringify({ action: "call", tool, arguments: args }),
      "http",
    ),
  ).structuredContent;
const poll = async (fn, done) => {
  for (let i = 0; i < 75; i++) {
    const response = fn();
    if (done(response)) return response;
    await sleep(110);
  }
  throw Error("workflow did not reach expected state");
};
const previous = JSON.parse(
  await readFile(join(out, "codex.json"), "utf8"),
).task;
const base = {
  ...input,
  input: {
    ...input.input,
    attachment_base64: Buffer.from(
      "AgentOS recovery synthetic attachment",
    ).toString("base64"),
  },
};
run(daemon, "permission", "studio", "enable");
let receipt;
try {
  const unavailable = await fetch("http://127.0.0.1:8765/mcp", {
    method: "POST",
    body: "{}",
  });
  const origin = await fetch("http://127.0.0.1:8765/mcp", {
    method: "POST",
    headers: { Origin: "https://unauthorized.invalid" },
    body: "{}",
  });
  assert.equal(unavailable.status, 401);
  assert.equal(origin.status, 403);
  assert.equal(runtime("stop").state, "stopped");
  const stopped = runtime("status");
  assert.equal(stopped.running, false);
  const cancel = call("task.start", {
    ...base,
    idempotency_key: input.idempotency_key + "-cancel2",
  });
  assert.equal(cancel.result.state, "ACCEPTED");
  const cancelled = call("task.cancel", { task_id: cancel.result.task_id });
  assert.equal(cancelled.result.state, "CANCELLED");
  runtime("start");
  const recover = call("task.start", {
    ...base,
    idempotency_key: input.idempotency_key + "-prewrite",
  });
  const id = recover.result.task_id;
  await poll(
    () => call("task.status", { task_id: id }),
    (r) => r.result.state === "RUNNING",
  );
  runtime("stop");
  runtime("start");
  const unknown = await poll(
    () => call("task.status", { task_id: id }),
    (r) => r.result.state === "UNKNOWN",
  );
  const resumed = call("operation.reconcile", { task_id: id });
  assert.equal(resumed.result.task_id, id);
  const restored = await poll(
    () => call("task.result", { task_id: id }),
    (r) => r.result.state === "SUCCEEDED",
  );
  const events = call("task.events", { task_id: id }).result;
  assert.ok(events.some((e) => e.step.includes("worker restarted")));
  runtime("stop");
  const older = runtime("rollback");
  assert.equal(older.result.version, "0.1.0");
  const updated = runtime("update", update);
  assert.equal(updated.result.version, "0.2.0");
  runtime("start");
  const again = call("task.result", { task_id: previous.task_id }).result;
  assert.deepEqual(again, previous);
  const ambiguous = call("task.result", {
    task_id: input.instance_id + "." + input.idempotency_key + "-recover",
  }).result;
  receipt = {
    security: {
      missing_token: unavailable.status,
      foreign_origin: origin.status,
    },
    stopped,
    cancelled: cancelled.result.state,
    unknown: unknown.result.state,
    recovered: restored.result,
    events,
    ambiguous_write: ambiguous,
    rollback: older.result.version,
    reupgrade: updated.result.version,
    original_task_readback: again.task_id,
  };
  await writeFile(
    join(out, "recovery.json"),
    JSON.stringify(receipt, null, 2) + "\n",
  );
} finally {
  run(daemon, "permission", "studio", "disable");
  runtime("start");
}
console.log(
  JSON.stringify({
    cancelled: receipt.cancelled,
    unknown: receipt.unknown,
    recovered: receipt.recovered.task_id,
    order: receipt.recovered.output.order_id,
    versions: [receipt.rollback, receipt.reupgrade],
  }),
);
