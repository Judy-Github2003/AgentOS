import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";

async function readReceipt(path) {
  const contents = await readFile(path);
  return {
    receipt: JSON.parse(contents.toString("utf8")),
    sha256: createHash("sha256").update(contents).digest("hex"),
  };
}

const [codex, deepseek, output] = process.argv.slice(2);
if (process.argv.length === 3 && process.argv[2] === "--help") {
  console.log("node mall-harness-evidence.mjs <Codex receipt JSON> <DeepSeek receipt JSON> <new comparison JSON>");
} else {
  assert(codex && deepseek && output && process.argv.length === 5, "Supply both native Host receipts and the comparison path");
  const originalCodex = await readReceipt(codex);
  const originalDeepSeek = await readReceipt(deepseek);
  const trials = [originalCodex.receipt, originalDeepSeek.receipt];
  const [left, right] = trials;
  assert.deepEqual(trials.map((trial) => trial.actor), ["codex", "deepseek"]);
  assert(trials.every((trial) => trial.mode === "live" && trial.state === "SUCCEEDED" && trial.replay?.sameOrder === true), "Both native Hosts must finish and replay safely");
  assert.notEqual(left.runId, right.runId, "Each Host must have a separate synthetic run");
  assert.notEqual(left.idempotencyKey, right.idempotencyKey, "Each Host must have a separate operation key");
  assert.notEqual(left.orderReference, right.orderReference, "Each Host must have a separate order");
  assert.deepEqual(left.gateway, right.gateway, "Both Hosts must use the same Gateway");
  assert.deepEqual(left.acp, right.acp, "Both Hosts must use the same Adapter ACP");

  const called = (trial) => [...new Set(trial.calls.map((call) => call.tool))].sort();
  const names = called(left);
  assert.deepEqual(names, called(right), "Hosts executed different Mall contracts");
  const inputSchemas = Object.fromEntries(names.map((name) => {
    const a = left.tools.find((tool) => tool.name === name)?.inputSchemaSha256;
    const b = right.tools.find((tool) => tool.name === name)?.inputSchemaSha256;
    assert(a && a === b, "Tool input schema differs across Hosts: " + name);
    return [name, a];
  }));
  const result = {
    sameGateway: true,
    sameAcp: true,
    schemaDigests: inputSchemas,
    acp: left.acp,
    runs: trials.map((trial, index) => ({
      actor: trial.actor,
      runId: trial.runId,
      orderReference: trial.orderReference,
      workflowMs: trial.calls.find((call) => call.label === "WORKFLOW").ms,
      replayMs: trial.calls.find((call) => call.label === "REPLAY").ms,
      receiptSha256: index === 0 ? originalCodex.sha256 : originalDeepSeek.sha256,
    })),
  };
  await writeFile(output, JSON.stringify(result, null, 2) + "\n", { flag: "wx" });
  console.log(JSON.stringify(result));
}
