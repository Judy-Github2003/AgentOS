// Use the Gateway's authenticated dedicated loopback only. The parent is
// agentos-pilotd with-host and credentials are never printed or stored.
import assert from "node:assert/strict";

const [actor, tool, encoded] = process.argv.slice(2);
assert.ok(["codex", "deepseek"].includes(actor));
assert.ok(["tools.list", "runtime.health", "mall.workflow.complete", "mall.operation.get", "mall.operation.reconcile", "mall.admin.order.get"].includes(tool));
const token = process.env["AGENTOS_" + actor.toUpperCase() + "_TOKEN"];
assert.match(token ?? "", /^[0-9a-f]{64}$/i);
const profile = process.env.AGENTOS_GATEWAY_PROFILE ?? "mall-reliability-024";
const port = { "mall-reliability-024": 18766, "mall-hardening-025": 18767 }[profile];
assert.ok(port, "Unrecognized dedicated Mall Gateway profile");
const url = "http://127.0.0.1:" + port + "/mcp";
const headers = {
  authorization: "Bearer " + token,
  accept: "application/json, text/event-stream",
  "content-type": "application/json",
};

async function rpc(message) {
  const response = await fetch(url, {
    method: "POST", headers, body: JSON.stringify({ jsonrpc: "2.0", ...message }),
    signal: AbortSignal.timeout(47000),
  });
  if (!response.ok) throw new Error("MCP HTTP " + response.status);
  const session = response.headers.get("mcp-session-id");
  if (session) headers["mcp-session-id"] = session;
  if (response.status === 202) return null;
  const data = await response.json();
  if (data.error) throw new Error("MCP RPC rejected (" + data.error.code + ")");
  return data.result;
}

try {
  const ready = await rpc({ id: 1, method: "initialize", params: {
    protocolVersion: "2025-11-25", capabilities: {},
    clientInfo: { name: "agentos-mall-reliability", version: port === 18767 ? "0.2.5" : "0.2.4" },
  } });
  headers["mcp-protocol-version"] = ready.protocolVersion;
  await rpc({ method: "notifications/initialized" });
  if (tool === "tools.list") {
    const listed = await rpc({ id: 2, method: "tools/list", params: {} });
    assert.ok(Array.isArray(listed?.tools));
    console.log(JSON.stringify({ ok: true, result: { names: listed.tools.map(entry => entry.name).sort() } }));
    process.exit(0);
  }
  const result = await rpc({ id: 2, method: "tools/call", params: {
    name: tool, arguments: JSON.parse(encoded),
  } });
  if (result?.structuredContent && typeof result.structuredContent.ok === "boolean") {
    console.log(JSON.stringify(result.structuredContent));
  } else {
    console.log(JSON.stringify(JSON.parse(result.content[0].text)));
  }
} catch (error) {
  console.log(JSON.stringify({ ok: false, code: "campaign_transport_error", message: error.message }));
  process.exitCode = 2;
}
