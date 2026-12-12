// Produce a combined final report and retry missing database snapshots only.
// Reads native receipts and saved journals. Does not call the business adapter.
import assert from "node:assert/strict";
import { readdir } from "node:fs/promises";
import { basename, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { campaignStats, makeOutput, readJson, verify, writeJson } from "./mall-campaign-lib.mjs";

const cfg = parseArgs({ options: {
  input: { type: "string", multiple: true }, out: { type: "string" }, runs: { type: "string", default: "30" },
} }).values;
const runs = Number(cfg.runs);
assert.ok(cfg.input?.length && cfg.out && Number.isSafeInteger(runs) && runs >= 1 && runs <= 60);
const out = await makeOutput(cfg.out);
const readback = [];
const byRun = new Set();
const orders = new Set();
let commonContract;
let contractsMatch = true;
for (const supplied of cfg.input) {
  const folder = resolve(supplied);
  for (const file of (await readdir(folder)).filter(name => name.endsWith("-status.json")).sort()) {
    const prior = await readJson(join(folder, file));
    const { actor, runId } = prior;
    assert.ok(["codex", "deepseek"].includes(actor) && /^MALL-024-[A-Z0-9-]+-[a-f0-9]{8}$/u.test(runId));
    assert.ok(!byRun.has(runId), "Campaign inputs duplicate an experiment");
    byRun.add(runId);
    const result = { actor, runId, source: basename(folder), ...prior, verified: false };
    try {
      const receipt = await readJson(join(folder, actor + "-" + runId + ".json"));
      const journal = await readJson(join(folder, actor + "-" + runId + "-journal.json"));
      assert.equal(receipt.gateway?.profile, "mall-reliability-024");
      assert.equal(receipt.acp?.version, "0.2.4");
      assert.equal(receipt.state, "SUCCEEDED");
      assert.equal(receipt.replay?.sameOrder, true);
      assert.equal(journal.state, "SUCCEEDED");
      assert.equal(journal.actor, actor);
      assert.equal(journal.run_id, runId);
      assert.equal(journal.idempotency_key, runId);
      assert.equal(receipt.orderReference, journal.value.order_sn);
      assert.ok(!orders.has(receipt.orderReference), "Two distinct runs returned the same order");
      orders.add(receipt.orderReference);
      assert.equal(prior.phaseSequenceVerified, true);
      if (!commonContract) commonContract = prior.contract;
      contractsMatch &&= JSON.stringify(prior.contract) === JSON.stringify(commonContract);
      assert.ok(commonContract && Object.keys(commonContract.schemas).length === 4 &&
        Object.values(commonContract.schemas).every(hash => /^[0-9a-f]{64}$/u.test(hash)));

      const dbFile = actor + "-" + runId + "-db.json";
      let receiptFile = join(folder, dbFile);
      let db;
      try { db = await readJson(receiptFile); }
      catch (error) {
        if (error.code !== "ENOENT") throw error;
        receiptFile = join(out, dbFile);
        result.verifierRetried = true;
        db = await verify(runId, journal.value, receiptFile);
      }
      assert.equal(db.ok, true);
      assert.equal(db.isolation.distro, "AgentOS-Mall-Reliability-024");
      assert.equal(db.account.account, "mall_audit@%");
      assert.equal(db.run_id, runId);
      assert.equal(db.rows.order[0].order_sn, receipt.orderReference);
      result.orderReference = receipt.orderReference;
      result.checks = db.checks.length;
      result.duplicateOrders = db.rows.duplicate_probe[0].order_count - 1;
      result.duplicateShipments = db.rows.history.filter(row => row.status === 2).length - 1;
      result.unexpectedStock = db.rows.product[0].stock !== journal.value.stock_initial - journal.value.quantity;
      result.dispatchMinusEventSeconds = db.timestamp_policy.dispatchMinusEventSeconds;
      result.verified = true;
      result.verificationEvidence = { folder: result.verifierRetried ? basename(out) : basename(folder), file: dbFile };
    } catch (error) { result.readbackError = error.message; }
    readback.push(result);
  }
}
const hosts = Object.fromEntries(["codex", "deepseek"].map(actor => {
  const rows = readback.filter(item => item.actor === actor);
  const checked = rows.filter(item => item.verified);
  return [actor, {
    ...campaignStats(rows, null, item => item.workflowMs),
    nativeSucceeded: rows.filter(item => item.nativeState === "SUCCEEDED" && item.replayMatches).length,
    independentlyVerified: checked.length,
    verifierRechecks: checked.filter(item => item.verifierRetried).length,
    failed: rows.filter(item => !item.verified && item.operationState !== "UNKNOWN").length,
    unknown: rows.filter(item => item.operationState === "UNKNOWN").length,
    checks: checked.reduce((total, item) => total + item.checks, 0),
    toolCalls: rows.reduce((total, item) => total + (item.toolCalls ?? 0), 0),
    duplicateOrders: checked.reduce((total, item) => total + item.duplicateOrders, 0),
    duplicateShipments: checked.reduce((total, item) => total + item.duplicateShipments, 0),
    unexpectedStock: checked.filter(item => item.unexpectedStock).length,
    oneSecondDispatchDeltas: checked.filter(item => item.dispatchMinusEventSeconds !== 0).length,
  }];
}));
const pass = contractsMatch && Object.values(hosts).every(item =>
  item.nativeSucceeded === runs && item.independentlyVerified === runs && item.attempted === runs &&
  !item.duplicateOrders && !item.duplicateShipments && !item.unexpectedStock);
await writeJson(join(out, "campaign-combined.json"), { pass, contractsMatch, commonContract, hosts, results: readback });
console.log(JSON.stringify({ pass, hosts }));
if (!pass) process.exitCode = 1;
