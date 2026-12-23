import assert from "node:assert/strict";
import { copyFile, mkdir, readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import {
  id, launch, openAdapter, operation, outDir, readJson, sha, sqlSnapshot, verifier, writeJson,
} from "./mall-025-client.mjs";

const [adapterPath, runtimePath, outputPath] = process.argv.slice(2);
assert.ok(adapterPath && runtimePath && outputPath, "ADAPTER RUNTIME_WITH_MANIFEST NEW_EVIDENCE_DIR required");
const adapter = resolve(adapterPath);
const runtime = resolve(runtimePath);
const out = await outDir(outputPath);
const manifest = await readJson(join(runtime, "manifest.json"));
assert.equal(manifest.version, "0.2.5");
assert.equal(sha(await readFile(adapter)), manifest.adapterSha256);
const actor = "studio";
const run = id("QUAL");
const key = run;
const client = await openAdapter(adapter, actor);
try {
  const complete = "mall.workflow.complete";
  const replies = {};
  replies[complete] = await client.call(complete, {run_id: run, idempotency_key: key});
  assert.equal(replies[complete].ok, true, replies[complete].message);
  const order = replies[complete].result;
  assert.match(order.order_sn, /^\d{18}$/u);
  for (const name of ["mall.operation.get", "mall.operation.reconcile", "mall.admin.order.get"]) {
    replies[name] = await client.call(name, {idempotency_key: key});
    assert.equal(replies[name].ok, true, name);
    const actual = replies[name].result;
    if (name === "mall.operation.get") {
      assert.equal(actual.state, "SUCCEEDED");
      assert.equal(actual.actor, actor);
      assert.equal(actual.run_id, run);
      assert.equal(actual.idempotency_key, key);
      assert.equal(actual.value.order_sn, order.order_sn);
    } else {
      assert.equal(actual.order_sn, order.order_sn);
      assert.equal(actual.order_id, order.order_id);
    }
  }
  const replay = await client.call(complete, {run_id: run, idempotency_key: key});
  assert.equal(replay.replayed, true);
  assert.equal(replay.result.order_sn, order.order_sn);
  const snapshotFile = join(out, "sql-final.json");
  const snapshot = await sqlSnapshot(run, order, snapshotFile);
  assert.ok(snapshot.checks.length >= 27);
  const verification = join(runtime, "verification");
  await mkdir(verification);
  await copyFile(snapshotFile, join(verification, "sql-final.json"));
  await copyFile(verifier, join(verification, "mall-verify.mjs"));
  await copyFile(adapter, join(runtime, "agentos-mall-adapter.exe"));
  const runs = [];
  for (const [tool, value] of Object.entries(replies)) {
    const name = "call-" + tool + ".json";
    const identity = {
      tool, operationId: operation(actor, key), idempotencyKey: key, runId: run,
      orderSn: order.order_sn, verifiedApiResult: true, result: value,
    };
    await writeJson(join(out, name), identity);
    await copyFile(join(out, name), join(verification, name));
    runs.push({
      capability: tool, status: "VERIFIED", operationId: identity.operationId,
      idempotencyKey: key, runId: run, orderSn: order.order_sn,
      callEvidence: "verification/" + name, independentEvidence: "verification/sql-final.json",
      requiredChecks: snapshot.checks.map(check => check.field).sort(),
    });
  }
  await writeJson(join(verification, "contract.json"), {
    schemaVersion: "agentos.acp.verification.v1", target: manifest.id, targetBuilds: manifest.targetCommits,
    toolSchemaSha256: sha(await readFile(join(runtime, "tools.json"))),
    adapterSha256: manifest.adapterSha256, verifierVersion: "0.2.5",
    verifierPath: "verification/mall-verify.mjs", verifierSha256: sha(await readFile(verifier)),
    credentialReference: "wsl:AgentOS-Mall-Hardening-025/mysql/mall_audit@%", runs,
  });
  await writeJson(join(out, "qualification.json"), {
    run, actor, orderSn: order.order_sn, tools: Object.keys(replies), checks: snapshot.checks.length,
    replayed: true, runtime, liveVerified: true,
  });
  console.log(JSON.stringify({run, orderSn: order.order_sn, tools: runs.length, sqlChecks: snapshot.checks.length}));
} finally { client.close(); }
