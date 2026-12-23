// Native Host trials with independent SELECT-only Mall verification.
import assert from "node:assert/strict";
import { join } from "node:path";
import { parseArgs } from "node:util";
import {
  NODE, campaignStats, checks, execute, journalPath, makeOutput, newRun, readJson, success, verify, writeJson,
} from "./mall-campaign-lib.mjs";

const cfg = parseArgs({ options: {
  gateway: { type: "string" }, codex: { type: "string" }, modules: { type: "string" },
  out: { type: "string" }, runs: { type: "string", default: "10" }, concurrency: { type: "string", default: "2" },
} }).values;
assert.ok(cfg.gateway && cfg.codex && cfg.modules && cfg.out, "Supply --gateway --codex --modules --out");
const runs = Number(cfg.runs), concurrency = Number(cfg.concurrency);
assert.ok(Number.isInteger(runs) && runs >= 1 && runs <= 30 && Number.isInteger(concurrency) && concurrency >= 1 && concurrency <= 3);
const out = await makeOutput(cfg.out);
const profiles = {};
for (const actor of ["codex", "deepseek"]) {
  const result = await execute(cfg.gateway, ["profile", actor, "apply"]).done;
  profiles[actor] = success(result, "Could not prepare " + actor + " reliability profile").path;
  success(await execute(cfg.gateway, ["permission", actor, "enable"]).done, "Could not enable " + actor + " in the reliability lab");
}

const started = performance.now();
const assignments = Array.from({ length: runs }, (_, i) => ["codex", "deepseek"].map(actor => ({
  actor, run: newRun((actor === "codex" ? "C" : "D") + (i + 1)),
}))).flat();
async function trial({ actor, run }) {
  const start = performance.now();
  const nativeArgs = [checks("mall-" + actor + ".mjs"), "--profile", profiles[actor], "--reliability-024", "true",
    "--run-id", run, "--idempotency-key", run, "--out", out];
  const invoked = actor === "codex"
    ? execute(cfg.gateway, ["with-host", "codex", NODE, ...nativeArgs, "--codex", cfg.codex])
    : execute(NODE, [...nativeArgs, "--modules", cfg.modules]);
  const outcome = await invoked.done;
  const status = { actor, runId: run, nativeExitCode: outcome.code, nativeMs: outcome.ms };
  try {
    const receipt = await readJson(join(out, actor + "-" + run + ".json"));
    status.nativeState = receipt.state;
    status.workflowMs = receipt.calls.find(call => call.label === "WORKFLOW")?.ms;
    status.toolCalls = receipt.calls.length;
    status.replayMatches = receipt.replay?.sameOrder === true;
    if (receipt.acp && receipt.gateway && receipt.tools) {
      const called = [...new Set(receipt.calls.map(call => call.tool))].sort();
      status.contract = {
        acp: receipt.acp, gateway: receipt.gateway,
        schemas: Object.fromEntries(called.map(name => [name, receipt.tools.find(tool => tool.name === name)?.inputSchemaSha256])),
      };
    }
    const operation = await readJson(journalPath(actor, run));
    status.operationState = operation.state;
    await writeJson(join(out, actor + "-" + run + "-journal.json"), operation);
    if (operation.state === "SUCCEEDED") {
      const phases = ["order_created", "payment_simulated", "shipment_readback", "receipt_confirmed", "completed"];
      let offset = -1;
      for (const phase of phases) {
        const next = operation.checkpoints.indexOf(phase, offset + 1);
        assert.ok(next > offset, "Missing or unordered adapter checkpoint " + phase);
        offset = next;
      }
      status.phaseSequenceVerified = true;
      const db = await verify(run, operation.value, join(out, actor + "-" + run + "-db.json"));
      status.orderReference = operation.value.order_sn;
      status.verified = db.ok;
      status.checks = db.checks.length;
      status.timestampTies = [
        ["created_at", "paid_at"], ["paid_at", "shipped_at"], ["shipped_at", "received_at"],
      ].filter(([a, b]) => db.rows.order[0][a] === db.rows.order[0][b]).length;
      status.duplicateOrders = Math.max(0, db.rows.duplicate_probe[0].order_count - 1);
      status.duplicateShipments = Math.max(0, db.rows.history.filter(row => row.status === 2).length - 1);
      status.unexpectedStock = db.rows.product[0].stock !== operation.value.stock_initial - operation.value.quantity;
    }
  } catch (error) {
    status.evidenceError = error.message;
  } finally {
    status.totalMs = Math.round(performance.now() - start);
    await writeJson(join(out, actor + "-" + run + "-status.json"), status);
    console.log(JSON.stringify(status));
  }
  return status;
}

const results = [];
for (let start = 0; start < assignments.length; start += concurrency) {
  results.push(...await Promise.all(assignments.slice(start, start + concurrency).map(trial)));
}
const duration = Math.round(performance.now() - started);
const hosts = Object.fromEntries(["codex", "deepseek"].map(actor => {
  const rows = results.filter(item => item.actor === actor);
  const verifiedRows = rows.filter(row => row.verified);
  const unknown = rows.filter(row => row.operationState === "UNKNOWN").length;
  return [actor, {
    ...campaignStats(rows, duration, row => row.workflowMs),
    nativeSucceeded: rows.filter(row => row.nativeState === "SUCCEEDED" && row.replayMatches).length,
    independentlyVerified: verifiedRows.length,
    unknown,
    failed: rows.length - verifiedRows.length - unknown,
    strictCheckCount: verifiedRows.reduce((sum, row) => sum + row.checks, 0),
    toolCalls: rows.reduce((sum, row) => sum + (row.toolCalls ?? 0), 0),
    duplicateOrders: verifiedRows.reduce((sum, row) => sum + row.duplicateOrders, 0),
    duplicateShipments: verifiedRows.reduce((sum, row) => sum + row.duplicateShipments, 0),
    unexpectedStock: verifiedRows.filter(row => row.unexpectedStock).length,
    secondPrecisionTies: verifiedRows.reduce((sum, row) => sum + row.timestampTies, 0),
  }];
}));
const orders = results.flatMap(row => row.orderReference ? [row.orderReference] : []);
const contract = results.find(row => row.contract && row.nativeState === "SUCCEEDED")?.contract;
const sharedContract = !!contract && Object.keys(contract.schemas).length === 4 &&
  Object.values(contract.schemas).every(digest => /^[0-9a-f]{64}$/u.test(digest)) &&
  results.every(row => JSON.stringify(row.contract) === JSON.stringify(contract));
const pass = sharedContract && new Set(orders).size === orders.length && Object.values(hosts).every(host =>
  host.nativeSucceeded === runs && host.independentlyVerified === runs && !host.duplicateOrders &&
  !host.duplicateShipments && !host.unexpectedStock);
await writeJson(join(out, "campaign.json"), { pass, concurrency, sharedContract, contract, hosts, results });
if (!pass) process.exitCode = 1;
