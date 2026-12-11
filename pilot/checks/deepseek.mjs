import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile, writeFile, mkdir } from "node:fs/promises";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { Context } from "@deepseek-ai/cordis";
import ToolsService from "@deepseek-ai/dsh-tools";
import SystemPrompt from "@deepseek-ai/dsh-system-prompt";
import * as native from "@deepseek-ai/dsh-tool-executor-native";
import * as mcp from "@deepseek-ai/dsh-mcp-client";

const [profile, fixtures, out] = process.argv.slice(2);
const [mcpEntry] = JSON.parse(await readFile(profile, "utf8"));
const inputs = JSON.parse(await readFile(fixtures, "utf8"));
const ctx = new Context();
const fibers = [];
const timer = setTimeout(() => process.exit(2), 180000);
try {
  for (const [plugin, config] of [
    [SystemPrompt, undefined],
    [ToolsService, undefined],
    [native, undefined],
    [mcp, mcpEntry.config],
  ]) {
    const fiber = ctx.plugin(plugin, config);
    fibers.push(fiber);
    await fiber.await();
  }
  let names = [];
  for (let i = 0; i < 80; i++) {
    names = (ctx.tools?.definitions() ?? []).map((t) => t.name);
    if (names.some((n) => n.includes("runtime_health"))) break;
    await sleep(250);
  }
  function bind(raw) {
    const hash = createHash("sha256")
      .update("agentos\0" + raw)
      .digest("hex")
      .slice(0, 12);
    return "mcp__agentos__" + raw.replaceAll(".", "_") + "_" + hash;
  }
  const calls = [];
  async function call(raw, args = {}) {
    const name = bind(raw);
    assert.ok(names.includes(name), JSON.stringify(names));
    const result = await ctx.tools.execute({
      calls: [
        {
          type: "tool-call",
          id: "pilot-" + calls.length,
          name,
          arguments: JSON.stringify(args),
        },
      ],
      signal: AbortSignal.timeout(35000),
    });
    calls.push(raw);
    const entry = result.results[0].result;
    const value = entry.value ?? entry.output ?? entry.result ?? entry.content;
    function locate(obj) {
      if (!obj || typeof obj !== "object") return null;
      if (obj.structuredContent?.ok !== undefined) return obj.structuredContent;
      if (obj.ok !== undefined) return obj;
      if (obj.type === "text" && typeof obj.text === "string") {
        try {
          return locate(JSON.parse(obj.text));
        } catch {}
      }
      for (const v of Object.values(obj)) {
        const x = locate(v);
        if (x) return x;
      }
      return null;
    }
    const data = locate(value) ?? locate(entry);
    assert.ok(data, JSON.stringify(entry));
    return data;
  }
  const health = await call("runtime.health");
  assert.equal(health.result.version, "0.2.0");
  const acps = await call("acp.list");
  assert.equal(acps.result.length, 2);
  const results = [];
  for (const req of [inputs.odooDeep, inputs.dolibarr]) {
    const t = performance.now();
    const started = await call("task.start", req);
    assert.equal(started.ok, true, JSON.stringify(started));
    const acceptedMs = Math.round(performance.now() - t);
    const id = started.result.task_id;
    let r;
    for (let i = 0; i < 85; i++) {
      r = await call("task.status", { task_id: id });
      if (
        ["FAILED", "UNKNOWN", "SUCCEEDED", "CANCELLED"].includes(r.result.state)
      )
        break;
      await sleep(600);
    }
    const events = await call("task.events", { task_id: id });
    results.push({
      task: r.result,
      events: events.result,
      acceptedMs,
      lifecycle_ms: Math.round(performance.now() - t),
    });
  }
  const receipt = {
    host: "DeepSeek Harness Cordis + official MCP plugin + native tool executor",
    version: "0.2.2-rc.1",
    tools: names,
    health,
    acps,
    calls,
    results,
  };
  await mkdir(out, { recursive: true });
  await writeFile(
    join(out, "deepseek.json"),
    JSON.stringify(receipt, null, 2) + "\n",
  );
  console.log(JSON.stringify(results));
  assert.ok(results.every((x) => x.task.state === "SUCCEEDED"));
} finally {
  clearTimeout(timer);
  for (const fiber of fibers.reverse()) await fiber.dispose();
}
