import { createHash } from "node:crypto";
import { mkdtemp, readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { basename, isAbsolute, join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";
import { descriptor, ensure, options, runTrial, unwrap } from "./mall-harness-common.mjs";

const usage = "node mall-deepseek.mjs --modules <installed Cordis dependency directory> --profile <generated lab cordis.patch.yml> --run-id <synthetic id> --idempotency-key <operation key> --out <directory> [--contract <JSON>]";
if (process.argv.length === 3 && process.argv[2] === "--help") {
  console.log(usage);
} else {
  await start();
}

async function start() {
  try {
    const config = await options(process.argv.slice(2), ["modules", "profile"]);
    const moduleRoot = resolve(config.modules);
    const data = JSON.parse((await readFile(config.profile, "utf8")).replace(/^\uFEFF/, ""));
    const profiles = Array.isArray(data)
      ? data.filter((row) => row.id === "mcp-agentos" && row.name === "@deepseek-ai/dsh-mcp-client")
      : [];
    ensure(profiles.length === 1, "EXPECTED_MALL_CORDIS_PROFILE");
    const entry = profiles[0].config;
    const args = ["relay", "deepseek", "mall-lab"];
    ensure(entry?.serverName === "agentos" && entry.transport === "stdio"
      && typeof entry.command === "string" && isAbsolute(entry.command)
      && basename(entry.command).toLowerCase() === "agentos-pilotd.exe"
      && JSON.stringify(entry.args) === JSON.stringify(args), "EXPECTED_ISOLATED_MALL_RELAY");
    const privateCwd = await mkdtemp(join(tmpdir(), "agentos-mall-deepseek-"));
    process.chdir(privateCwd);
    await runTrial({
      actor: "deepseek",
      harness: "DeepSeek Harness Cordis / official MCP plugin / native tool executor",
      config,
      connect: () => connect(moduleRoot, { command: entry.command, args }, config.contract),
    });
  } catch (error) {
    console.error(JSON.stringify({ actor: "deepseek", outcome: "FAILED", code: typeof error.code === "string" ? error.code : "RUNNER_SETUP_FAILED" }));
    process.exitCode = 1;
  }
}

function boundName(raw) {
  const hash = createHash("sha256").update("agentos\0" + raw).digest("hex").slice(0, 12);
  return "mcp__agentos__" + raw.replaceAll(".", "_") + "_" + hash;
}

async function connect(moduleRoot, relay, contract) {
  const require = createRequire(join(moduleRoot, "package.json"));
  const modules = [
    "cordis", "dsh-tools", "dsh-system-prompt", "dsh-tool-executor-native", "dsh-mcp-client",
  ];
  const [cordis, service, prompt, native, mcp] = await Promise.all(
    modules.map((name) => import(pathToFileURL(require.resolve("@deepseek-ai/" + name)).href)),
  );
  const versionNames = ["dsh", ...modules];
  const versions = Object.fromEntries(await Promise.all(versionNames.map(async (name) => {
    const meta = JSON.parse(await readFile(join(moduleRoot, "node_modules", "@deepseek-ai", name, "package.json"), "utf8"));
    return [name, meta.version];
  })));

  const ctx = new cordis.Context();
  const fibers = [];
  let callId = 0;
  async function close() {
    for (const fiber of fibers.reverse()) {
      try {
        await fiber.dispose();
      } catch {
        // Continue disposing the other plugins when one has already stopped.
      }
    }
    fibers.length = 0;
  }
  try {
    for (const [plugin, config] of [
      [prompt.default, undefined],
      [service.default, undefined],
      [native, undefined],
      [mcp, {
        serverName: "agentos", transport: "stdio",
        command: relay.command, args: relay.args,
        toolCallTimeoutMs: 50000, failOnStartupError: true,
      }],
    ]) {
      const fiber = ctx.plugin(plugin, config);
      fibers.push(fiber);
      await fiber.await();
    }
    const expected = ["runtime.health", "acp.list", contract.workflowTool, contract.operationTool];
    if (contract.verifyTool) expected.push(contract.verifyTool);
    let defs = new Map();
    for (let attempt = 0; attempt < 80; attempt++) {
      defs = new Map((ctx.tools?.definitions() ?? []).map((definition) => [definition.name, definition]));
      if (expected.every((raw) => defs.has(boundName(raw)))) break;
      await sleep(250);
    }
    ensure(expected.every((raw) => defs.has(boundName(raw))), "DEEPSEEK_NATIVE_MCP_TOOL_NOT_FOUND");
    const tools = expected.map((raw) => {
      const name = boundName(raw);
      return descriptor(raw, name, defs.get(name)?.parameters);
    });
    return {
      version: versions,
      tools,
      toolCallId: () => "mall-deepseek-" + (callId + 1),
      close,
      async call(tool, args) {
        const name = boundName(tool);
        ensure(defs.has(name), "DEEPSEEK_NATIVE_MCP_TOOL_NOT_FOUND");
        const response = await ctx.tools.execute({
          calls: [{
            type: "tool-call", id: "mall-deepseek-" + (++callId), name,
            arguments: JSON.stringify(args),
          }],
          signal: AbortSignal.timeout(55000),
        });
        return unwrap(response?.results?.[0]?.result);
      },
    };
  } catch (cause) {
    await close();
    throw cause;
  }
}
