import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const PROFILE = "mall-reliability-024";
export const GATEWAY_STATE = join(process.env.LOCALAPPDATA, "AgentOS-Discovery-Lab", "mall-reliability-gateway-024");
export const NODE = process.execPath;
export const checks = name => fileURLToPath(new URL(name, import.meta.url));
export const campaignEnv = { ...process.env, AGENTOS_GATEWAY_PROFILE: PROFILE };

export function execute(file, args, timeout = 95000, input) {
  const start = performance.now();
  const child = spawn(file, args, {
    windowsHide: true, env: campaignEnv, stdio: [input === undefined ? "ignore" : "pipe", "pipe", "pipe"],
  });
  const done = new Promise((accept, reject) => {
    let stdout = "", stderr = "";
    child.stdout.setEncoding("utf8").on("data", chunk => { stdout = (stdout + chunk).slice(-100_000); });
    child.stderr.setEncoding("utf8").on("data", chunk => { stderr = (stderr + chunk).slice(-10_000); });
    const deadline = setTimeout(() => child.kill(), timeout);
    child.once("error", error => { clearTimeout(deadline); reject(error); });
    child.once("close", (code, signal) => {
      clearTimeout(deadline);
      const ms = Math.round(performance.now() - start);
      accept({ code, signal, stdout, stderr, ms });
    });
  });
  if (input !== undefined) {
    child.stdin.on("error", () => { /* The process may have exited before accepting input. */ });
    child.stdin.end(input);
  }
  return { child, done };
}

export function readJson(path) {
  return readFile(path, "utf8").then(body => JSON.parse(body.replace(/^\uFEFF/, "")));
}

export function writeJson(path, value) {
  return writeFile(path, JSON.stringify(value, null, 2) + "\n", { flag: "wx" });
}

export function success(result, message) {
  assert.equal(result.code, 0, message);
  return JSON.parse(result.stdout.trim());
}

export function newRun(prefix) {
  assert.match(prefix, /^[a-zA-Z0-9-]{2,16}$/);
  return "MALL-024-" + prefix + "-" + randomBytes(4).toString("hex");
}

export async function makeOutput(path) {
  const out = resolve(path);
  await mkdir(out);
  return out;
}

export function journalPath(actor, key) {
  const digest = createHash("sha256").update(actor + "\0" + key).digest("hex");
  return join(GATEWAY_STATE, "operations", "operation-" + digest + ".json");
}

export function campaignStats(samples, end, extract) {
  const values = samples.map(extract).filter(Number.isFinite).sort((a, b) => a - b);
  const at = q => values[Math.ceil(values.length * q) - 1] ?? null;
  return { attempted: samples.length, sampleCount: values.length, p50Ms: at(0.5), p95Ms: at(0.95), elapsedMs: end };
}

export function verifier(run, order, out) {
  const fields = [
    ["sku", order.sku], ["customer", order.customer_username], ["order-sn", order.order_sn],
    ["delivery-sn", order.delivery_sn], ["company", order.delivery_company], ["category", order.category],
    ["product-sn", order.product_sn], ["address-detail", order.address_detail], ["unit-price", order.unit_price],
    ["quantity", order.quantity], ["pay-amount", order.pay_amount], ["pay-type", order.pay_type],
    ["initial-stock", order.stock_initial],
  ].flatMap(([name, value]) => {
    assert.ok(typeof value === "string" || typeof value === "number", name);
    return ["--" + name, String(value)];
  });
  return execute(NODE, [checks("mall-verify.mjs"), "--reliability-024", "--run-id", run, "--out", out, ...fields]);
}

export async function verify(run, order, out) {
  const proc = verifier(run, order, out);
  const result = await proc.done;
  try {
    return await readJson(out);
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
    const message = result.stderr.match(/Isolated Docker\/MySQL command failed \([A-Z0-9]+\)/)?.[0] ??
      "SQL verifier returned no evidence";
    throw new Error(message + " (exit " + result.code + ")");
  }
}

export async function call(gateway, actor, tool, args, out) {
  const raw = await execute(gateway, ["with-host", actor, NODE, checks("mall-campaign-call.mjs"), actor, tool, JSON.stringify(args)]).done;
  let reply;
  try { reply = JSON.parse(raw.stdout.trim()); }
  catch { reply = { ok: false, code: "missing_gateway_response" }; }
  const receipt = { actor, tool, args, reply, durationMs: raw.ms, exitCode: raw.code };
  if (out) await writeJson(out, receipt);
  return receipt;
}
