import { createHash } from "node:crypto";
import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";

const GATEWAYS = {
  "0.2.3": { profile: "mall-lab", version: "0.2.3", url: "http://127.0.0.1:18765/mcp" },
  "0.2.4": { profile: "mall-reliability-024", version: "0.2.4", url: "http://127.0.0.1:18766/mcp" },
  "0.2.5": { profile: "mall-hardening-025", version: "0.2.5", url: "http://127.0.0.1:18767/mcp" },
};
export const DEFAULT_CONTRACT = {
  workflowTool: "mall.workflow.complete",
  operationTool: "mall.operation.get",
  runIdArgument: "run_id",
  workflowKeyArgument: "idempotency_key",
  operationKeyArgument: "idempotency_key",
  workflowOrderPath: null,
  operationOrderPath: null,
  verifyTool: null,
  verifyOrderArgument: "order_sn",
};

const ID = /^[A-Za-z0-9][A-Za-z0-9._:-]{3,111}$/;
const FIELD = /^[A-Za-z_][A-Za-z0-9_]{0,63}$/;
const ORDER = /^[A-Za-z0-9][A-Za-z0-9_-]{0,79}$/;
const ARGUMENTS = new Set(["out", "run-id", "idempotency-key", "contract", "setup-only", "reliability-024", "hardening-025"]);
const SAFE_FIELDS = new Set([
  "ok", "code", "state", "status", "actor", "result", "operation",
  "run_id", "runId", "idempotency_key", "idempotencyKey", "operation_id", "operationId",
  "product", "product_id", "productId", "product_name", "productName", "category_id", "categoryId",
  "sku", "sku_id", "skuId", "sku_code", "skuCode", "member_id", "memberId",
  "customer_id", "customerId", "address_id", "addressId",
  "cart_id", "cartId", "order", "order_id", "orderId", "order_sn", "orderSn",
  "order_number", "orderNumber", "order_status", "orderStatus", "quantity",
  "price", "unit_price", "unitPrice", "amount", "total_amount", "totalAmount",
  "pay_amount", "payAmount", "payment", "payment_status", "paymentStatus",
  "delivery", "delivery_company", "deliveryCompany", "delivery_sn", "deliverySn",
  "tracking_number", "trackingNumber", "shipment", "received", "received_at", "receivedAt",
  "receipt", "stock", "stock_before", "stockBefore", "stock_after", "stockAfter", "reused",
  "replayed", "steps", "verified", "verified_tables",
]);
const REF_FIELDS = ["order_sn", "orderSn", "order_number", "orderNumber", "order_id", "orderId"];
const SUCCESS = new Set(["SUCCEEDED", "COMPLETED", "COMMITTED", "SUCCESS"]);

class TrialError extends Error {
  constructor(code) {
    super(code);
    this.code = code;
  }
}

export function ensure(test, code) {
  if (!test) throw new TrialError(code);
}

export async function options(argv, hostFlags) {
  const keys = new Set([...ARGUMENTS, ...hostFlags]);
  const args = {};
  for (let i = 0; i < argv.length; i += 2) {
    const name = argv[i]?.slice(2);
    ensure(argv[i]?.startsWith("--") && keys.has(name) && !Object.hasOwn(args, name) && argv[i + 1]?.length, "INVALID_ARGUMENTS");
    args[name] = argv[i + 1];
  }
  for (const name of [...hostFlags, "out", "run-id", "idempotency-key"]) {
    ensure(Object.hasOwn(args, name), "MISSING_" + name.toUpperCase().replaceAll("-", "_"));
  }
  ensure(ID.test(args["run-id"]) && ID.test(args["idempotency-key"]), "INVALID_RUN_OR_OPERATION_ID");
  ensure(args["setup-only"] === undefined || args["setup-only"] === "true", "INVALID_SETUP_ONLY_FLAG");
  ensure(args["reliability-024"] === undefined || args["reliability-024"] === "true", "INVALID_RELIABILITY_FLAG");
  ensure(args["hardening-025"] === undefined || args["hardening-025"] === "true", "INVALID_HARDENING_FLAG");
  ensure(!args["reliability-024"] || !args["hardening-025"], "CONFLICTING_GATEWAY_FLAGS");
  const contract = { ...DEFAULT_CONTRACT };
  if (args.contract) {
    const supplied = JSON.parse((await readFile(args.contract, "utf8")).replace(/^\uFEFF/, ""));
    ensure(supplied && typeof supplied === "object" && !Array.isArray(supplied), "INVALID_CONTRACT");
    for (const [key, value] of Object.entries(supplied)) {
      ensure(Object.hasOwn(DEFAULT_CONTRACT, key), "UNKNOWN_CONTRACT_FIELD");
      contract[key] = value;
    }
  }
  ensure(/^mall\.[a-z0-9_.]+\.complete$/.test(contract.workflowTool), "INVALID_WORKFLOW_TOOL");
  ensure(["mall.operation.get", "mall.operation.status"].includes(contract.operationTool), "INVALID_OPERATION_READER");
  ensure(!contract.verifyTool || contract.verifyTool === "mall.order.verify", "INVALID_VERIFIER");
  for (const key of ["runIdArgument", "workflowKeyArgument", "operationKeyArgument", "verifyOrderArgument"]) {
    ensure(typeof contract[key] === "string" && FIELD.test(contract[key]), "INVALID_CONTRACT_ARGUMENT");
  }
  ensure(contract.runIdArgument !== contract.workflowKeyArgument, "DUPLICATE_WORKFLOW_ARGUMENT");
  for (const key of ["workflowOrderPath", "operationOrderPath"]) {
    ensure(contract[key] === null || typeof contract[key] === "string" && contract[key].split(".").every((field) => FIELD.test(field)), "INVALID_ORDER_PATH");
  }
  const gateway = GATEWAYS[args["hardening-025"] === "true" ? "0.2.5" : args["reliability-024"] === "true" ? "0.2.4" : "0.2.3"];
  return { ...args, out: resolve(args.out), contract, gateway, setupOnly: args["setup-only"] === "true" };
}

export function requiredTools(contract, setupOnly) {
  const names = ["runtime.health", "acp.list"];
  if (!setupOnly) {
    names.push(contract.workflowTool, contract.operationTool);
    if (contract.verifyTool) names.push(contract.verifyTool);
  }
  return names;
}

function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === "object") {
    return Object.fromEntries(Object.keys(value).sort().map((key) => [key, canonical(value[key])]));
  }
  return value;
}

export function descriptor(name, exposedName, inputSchema) {
  const schema = inputSchema && typeof inputSchema === "object" ? canonical(inputSchema) : null;
  return {
    name, exposedName, inputSchema: schema,
    inputSchemaSha256: schema
      ? createHash("sha256").update(JSON.stringify(schema)).digest("hex")
      : null,
  };
}

function filtered(value, depth = 0) {
  if (depth > 8) return undefined;
  if (value === null || typeof value === "boolean" || typeof value === "number") return value;
  if (typeof value === "string") return value.replace(/[\u0000-\u001F]/g, "").slice(0, 160);
  if (Array.isArray(value)) return value.slice(0, 30).map((item) => filtered(item, depth + 1));
  if (!value || typeof value !== "object") return undefined;
  return Object.fromEntries(Object.entries(value)
    .filter(([key]) => SAFE_FIELDS.has(key))
    .map(([key, child]) => [key, filtered(child, depth + 1)]));
}

export function unwrap(value, depth = 0) {
  if (!value || depth > 8) return null;
  if (typeof value === "string" && value.length <= 256 * 1024) {
    try {
      return unwrap(JSON.parse(value), depth + 1);
    } catch {
      return null;
    }
  }
  if (typeof value !== "object") return null;
  if (typeof value.ok === "boolean") return value;
  for (const child of Object.values(value)) {
    const found = unwrap(child, depth + 1);
    if (found) return found;
  }
  return null;
}

function valueAt(value, path) {
  return path?.split(".").reduce((cursor, field) => cursor && Object.hasOwn(cursor, field) ? cursor[field] : null, value);
}

function orderField(value, field, depth = 0) {
  if (!value || typeof value !== "object" || depth > 6) return null;
  if (Object.hasOwn(value, field) && ORDER.test(String(value[field]))) return String(value[field]);
  for (const child of Object.values(value)) {
    const found = orderField(child, field, depth + 1);
    if (found) return found;
  }
  return null;
}

function orderReference(reply, path) {
  if (path) {
    const value = valueAt(reply, path);
    return value != null && ORDER.test(String(value)) ? String(value) : null;
  }
  for (const field of REF_FIELDS) {
    const found = orderField(reply.result, field);
    if (found) return found;
  }
  return null;
}

function contractEvidence(health, acps, gateway) {
  ensure(health?.ok && health.result?.profile === gateway.profile && health.result?.acpRegistered === true, "MALL_GATEWAY_NOT_READY");
  ensure(health.result?.version === gateway.version, "UNEXPECTED_GATEWAY_VERSION");
  const acp = acps?.ok && Array.isArray(acps.result) && acps.result.find((item) => item.id === "macrozheng.mall");
  ensure(acp?.version === gateway.version, "MALL_ACP_NOT_ACTIVE");
  const digest = /^[0-9a-f]{64}$/i;
  ensure(digest.test(acp.adapterSha256) && digest.test(acp.evidenceSha256), "UNVERIFIED_MALL_ACP");
  const commits = ["backend", "admin", "storefront"].map((name) => [name, acp.targetCommits?.[name]]);
  ensure(commits.every(([, hash]) => typeof hash === "string" && /^[0-9a-f]{40}$/i.test(hash)), "INVALID_ACP_SOURCE_PINS");
  return {
    gateway,
    acp: {
      id: acp.id, version: acp.version, targetCommits: Object.fromEntries(commits),
      evidenceSha256: acp.evidenceSha256, adapterSha256: acp.adapterSha256,
    },
  };
}

export async function runTrial({ actor, harness, config, connect, mode = "live" }) {
  const { contract } = config;
  const runId = config["run-id"];
  const key = config["idempotency-key"];
  await mkdir(config.out, { recursive: true });
  const filename = join(config.out, actor + "-" + runId.replace(/:/g, "-") + ".json");
  const started = performance.now();
  const receipt = {
    mode: config.setupOnly ? "setup-only" : mode,
    actor, harness, runId, idempotencyKey: key,
    startedAt: new Date().toISOString(), state: "STARTED",
    calls: [],
  };
  const temporary = filename + ".tmp-" + process.pid;
  async function save() {
    await writeFile(temporary, JSON.stringify(receipt, null, 2) + "\n");
    await rename(temporary, filename);
  }
  await writeFile(filename, JSON.stringify(receipt, null, 2) + "\n", { flag: "wx" });
  let session;
  let stage = "CONNECT";
  try {
    session = await connect();
    receipt.harnessVersion = session.version;
    receipt.tools = session.tools;
    const lookup = new Map(session.tools.map((tool) => [tool.name, tool]));
    const required = requiredTools(contract, config.setupOnly);
    ensure(required.every((name) => lookup.get(name)?.inputSchema), "REQUIRED_TOOL_OR_SCHEMA_MISSING");

    async function call(label, tool, args) {
      const at = performance.now();
      const entry = { label, tool, ...(session.toolCallId ? { harnessCallId: session.toolCallId() } : {}) };
      receipt.calls.push(entry);
      stage = label;
      try {
        const reply = await session.call(tool, args);
        ensure(reply && typeof reply.ok === "boolean", "INVALID_STRUCTURED_RESULT");
        entry.ok = reply.ok;
        if (typeof reply.code === "string" && ID.test(reply.code)) entry.code = reply.code;
        return reply;
      } finally {
        entry.ms = Math.round(performance.now() - at);
      }
    }

    const health = await call("HEALTH", "runtime.health", {});
    const acps = await call("ACP", "acp.list", {});
    if (config.setupOnly) {
      ensure(health.ok && health.result?.version === config.gateway.version && health.result?.profile === config.gateway.profile, "MALL_GATEWAY_NOT_READY");
      ensure(acps.ok && Array.isArray(acps.result), "MALL_ACP_LIST_FAILED");
      receipt.gateway = config.gateway;
      receipt.acpCount = acps.result.length;
      receipt.acpRegistered = health.result.acpRegistered === true;
    } else {
      Object.assign(receipt, contractEvidence(health, acps, config.gateway));
      const workflowArgs = { [contract.runIdArgument]: runId, [contract.workflowKeyArgument]: key };
      const lookupArgs = { [contract.operationKeyArgument]: key };
      stage = "WORKFLOW";
      receipt.workflowStarted = true;
      await save();
      let first;
      try {
        first = await call("WORKFLOW", contract.workflowTool, workflowArgs);
        receipt.workflow = filtered(first);
      } catch {
        receipt.workflow = { ok: false, code: "NATIVE_WORKFLOW_RESPONSE_MISSING" };
      }
      const order = first ? orderReference(first, contract.workflowOrderPath) : null;

      const operation = await call("OPERATION_READBACK", contract.operationTool, lookupArgs);
      receipt.operation = filtered(operation);
      ensure(first?.ok && order, "WORKFLOW_RESULT_UNCONFIRMED");
      const reportedActor = first.result?.actor ?? first.actor;
      ensure(reportedActor == null || reportedActor === actor, "WORKFLOW_ACTOR_MISMATCH");
      ensure(operation.ok, "OPERATION_READBACK_FAILED");
      const state = operation.result?.state ?? operation.result?.status ?? operation.result?.operation?.state;
      if (typeof state === "string") ensure(SUCCESS.has(state.toUpperCase()), "OPERATION_IS_NOT_COMPLETED");
      ensure(orderReference(operation, contract.operationOrderPath) === order, "READBACK_ORDER_MISMATCH");
      receipt.orderReference = order;
      await save();

      const replay = await call("REPLAY", contract.workflowTool, workflowArgs);
      ensure(replay.ok && orderReference(replay, contract.workflowOrderPath) === order, "REPLAY_ORDER_MISMATCH");
      receipt.replay = { sameOrder: true };
      if (contract.verifyTool) {
        const verify = await call("VERIFIER", contract.verifyTool, { [contract.verifyOrderArgument]: order });
        receipt.verify = filtered(verify);
        ensure(verify.ok, "ADAPTER_VERIFIER_FAILED");
      }
    }
    receipt.state = "SUCCEEDED";
  } catch (error) {
    receipt.state = "FAILED";
    receipt.failure = { stage, code: error instanceof TrialError ? error.code : "HARNESS_TRANSPORT_OR_SETUP_FAILED" };
  } finally {
    try {
      await session?.close?.();
    } finally {
      receipt.elapsedMs = Math.round(performance.now() - started);
      receipt.finishedAt = new Date().toISOString();
      await save();
    }
  }
  console.log(JSON.stringify({ actor, runId, outcome: receipt.state, orderReference: receipt.orderReference, evidence: filename, failure: receipt.failure }));
  if (receipt.state !== "SUCCEEDED") process.exitCode = 1;
}
