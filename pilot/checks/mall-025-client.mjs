import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

export const root = join(process.env.LOCALAPPDATA, "AgentOS-Discovery-Lab");
export const gatewayState = join(root, "mall-hardening-gateway-025");
export const config = join(gatewayState, "mall-config.json");
export const verifier = fileURLToPath(new URL("mall-verify.mjs", import.meta.url));
export const repo = fileURLToPath(new URL("../../", import.meta.url));
export const id = (kind) => "MALL-025-" + kind + "-" + randomBytes(4).toString("hex");
export const sha = (data) => createHash("sha256").update(data).digest("hex");
export const operation = (actor, key) => sha(actor + "\0" + key);
export const readJson = async path => JSON.parse((await readFile(path, "utf8")).replace(/^\uFEFF/, ""));
export const writeJson = (path, data) => writeFile(path, JSON.stringify(data, null, 2) + "\n", { flag: "wx" });
export const outDir = async path => {
  const out = resolve(path); await mkdir(out); return out;
};

export function launch(file, args, env = process.env, deadlineMs = 120000) {
  const started = performance.now();
  const child = spawn(file, args, { windowsHide: true, env, stdio: ["ignore", "pipe", "pipe"] });
  const done = new Promise((accept, reject) => {
    const timer = setTimeout(() => child.kill(), deadlineMs);
    let stdout = "", stderr = "";
    child.stdout.setEncoding("utf8").on("data", chunk => { stdout = (stdout + chunk).slice(-200_000); });
    child.stderr.setEncoding("utf8").on("data", chunk => { stderr = (stderr + chunk).slice(-20_000); });
    child.once("error", error => { clearTimeout(timer); reject(error); });
    child.once("close", (code, signal) => {
      clearTimeout(timer);
      accept({ code, signal, stdout, stderr, durationMs: Math.round(performance.now() - started) });
    });
  });
  return { child, done };
}

export function adapterEnv(actor, scoped = config) {
  assert.ok(["studio", "codex", "deepseek"].includes(actor));
  return { ...process.env, AGENTOS_MALL_ACTOR: actor, AGENTOS_MALL_CONFIG: scoped, AGENTOS_MALL_WRITE: "1" };
}

export async function openAdapter(executable, actor = "studio", scoped = config) {
  const child = spawn(executable, ["--stdio"], {
    windowsHide: true, env: adapterEnv(actor, scoped), stdio: ["pipe", "pipe", "ignore"],
  });
  let sequence = 0;
  const pending = new Map();
  child.stdin.on("error", () => {});
  const lines = createInterface({ input: child.stdout });
  lines.on("line", line => {
    const message = JSON.parse(line);
    const handler = pending.get(message.id);
    if (!handler) return;
    clearTimeout(handler.timer);
    pending.delete(message.id);
    if (message.error) handler.reject(new Error("Adapter rejected MCP method " + message.error.code));
    else handler.resolve(message.result);
  });
  function ended(error) {
    for (const handler of pending.values()) {
      clearTimeout(handler.timer); handler.reject(error);
    }
    pending.clear();
  }
  child.on("error", ended);
  child.on("exit", () => ended(new Error("Adapter process exited")));
  function notify(method, params) {
    child.stdin.write(JSON.stringify({jsonrpc: "2.0", method, params}) + "\n");
  }
  function request(method, params) {
    const requestId = ++sequence;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        pending.delete(requestId); reject(new Error("Adapter request exceeded its deadline"));
      }, 48000);
      pending.set(requestId, { resolve, reject, timer });
      child.stdin.write(JSON.stringify({jsonrpc: "2.0", id: requestId, method, params}) + "\n");
    });
  }
  try {
    await request("initialize", {
      protocolVersion: "2025-11-25", capabilities: {},
      clientInfo: { name: "agentos-mall-qualification", version: "0.2.5" },
    });
    notify("notifications/initialized");
  } catch (error) { child.kill(); throw error; }
  return {
    call: async (tool, args) => {
      const response = await request("tools/call", {name: tool, arguments: args});
      return response.structuredContent ?? JSON.parse(response.content[0].text);
    },
    close: () => { lines.close(); child.stdin.end(); child.kill(); },
  };
}

export async function sqlSnapshot(run, order, output, phase = "final") {
  const fields = [
    ["sku", order.sku], ["customer", order.customer_username], ["order-sn", order.order_sn],
    ["delivery-sn", order.delivery_sn], ["company", order.delivery_company],
    ["category", order.category], ["product-sn", order.product_sn],
    ["address-detail", order.address_detail], ["unit-price", order.unit_price],
    ["quantity", order.quantity], ["pay-amount", order.pay_amount],
    ["pay-type", order.pay_type], ["initial-stock", order.stock_initial],
  ].filter(([, value]) => typeof value === "string" && value.length || typeof value === "number")
    .flatMap(([name, value]) => ["--" + name, String(value)]);
  const test = await launch(process.execPath, [verifier, "--hardening-025", "--phase", phase,
    "--run-id", run, "--out", output, ...fields], process.env, 120000).done;
  const snapshot = await readJson(output);
  assert.equal(test.code, 0, "Independent SQL failed field checks");
  assert.equal(snapshot.ok, true);
  assert.equal(snapshot.account.account, "mall_audit@%");
  return snapshot;
}
