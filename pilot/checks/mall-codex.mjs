import { spawn } from "node:child_process";
import { mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { descriptor, ensure, options, runTrial, unwrap } from "./mall-harness-common.mjs";

const usage = "node mall-codex.mjs --codex <codex.exe> --profile <generated lab config.toml> --run-id <synthetic id> --idempotency-key <operation key> --out <directory> [--contract <JSON>] [--setup-only true]";
if (process.argv.length === 3 && process.argv[2] === "--help") {
  console.log(usage);
} else {
  await start();
}

async function start() {
  let config;
  try {
    config = await options(process.argv.slice(2), ["codex", "profile"]);
    const profile = (await readFile(config.profile, "utf8")).replace(/^\uFEFF/, "").replace(/\r\n/g, "\n").trim();
    const expected = [
      "[mcp_servers.agentos]",
      'url = "' + config.gateway.url + '"',
      'bearer_token_env_var = "AGENTOS_CODEX_TOKEN"',
    ].join("\n");
    ensure(profile === expected, "EXPECTED_STANDALONE_MALL_CODEX_PROFILE");
    ensure(/^[0-9a-f]{64}$/i.test(process.env.AGENTOS_CODEX_TOKEN ?? ""), "MISSING_GATEWAY_HOST_CREDENTIAL");
    const home = await mkdtemp(join(tmpdir(), "agentos-mall-codex-"));
    await writeFile(join(home, "config.toml"), expected + "\n", { flag: "wx" });
    await runTrial({
      actor: "codex",
      harness: "Codex app-server / native MCP tool interface",
      config,
      connect: () => connect(resolve(config.codex), home),
    });
  } catch (error) {
    console.error(JSON.stringify({ actor: "codex", outcome: "FAILED", code: typeof error.code === "string" ? error.code : "RUNNER_SETUP_FAILED" }));
    process.exitCode = 1;
  }
}

async function connect(codex, home) {
  const app = spawn(codex, ["app-server", "--listen", "stdio://"], {
    cwd: home,
    env: { ...process.env, CODEX_HOME: home },
    stdio: ["pipe", "pipe", "ignore"],
    windowsHide: true,
  });
  const pending = new Map();
  let id = 0;
  let stopped = false;
  const lines = createInterface({ input: app.stdout });
  function failPending() {
    stopped = true;
    for (const reply of pending.values()) reply.reject(Error("Codex app-server stopped"));
    pending.clear();
  }
  app.on("error", failPending);
  app.on("exit", failPending);
  app.stdin.on("error", failPending);
  lines.on("line", (line) => {
    try {
      const reply = JSON.parse(line);
      const read = pending.get(reply.id);
      if (!read) return;
      if (reply.error) read.reject(Error("Codex native MCP RPC failed"));
      else read.resolve(reply.result);
    } catch {
      failPending();
    }
  });
  function write(method, params) {
    if (stopped) return Promise.reject(Error("Codex app-server stopped"));
    const requestId = ++id;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => finish(reject, Error("Codex native MCP RPC timed out")), 55000);
      function finish(callback, result) {
        clearTimeout(timer);
        pending.delete(requestId);
        callback(result);
      }
      pending.set(requestId, {
        resolve: (result) => finish(resolve, result),
        reject: (error) => finish(reject, error),
      });
      app.stdin.write(JSON.stringify({ id: requestId, method, params }) + "\n");
    });
  }
  function close() {
    failPending();
    lines.close();
    app.stdin.end();
    if (app.exitCode === null) app.kill();
  }
  try {
    const init = await write("initialize", {
      clientInfo: { name: "agentos-mall-acceptance", version: "0.2.3" },
      capabilities: { experimentalApi: true },
    });
    app.stdin.write('{"method":"initialized"}\n');
    const { thread } = await write("thread/start", {
      cwd: home,
      ephemeral: true,
      approvalPolicy: "never",
      sandbox: "read-only",
    });
    ensure(typeof thread?.id === "string", "CODEX_NATIVE_THREAD_FAILED");
    const status = await write("mcpServerStatus/list", { serverName: "agentos", threadId: thread.id });
    const listed = status?.data?.find((entry) => entry.name === "agentos");
    ensure(listed?.tools, "CODEX_MALL_MCP_SERVER_NOT_FOUND");
    const source = Array.isArray(listed.tools)
      ? listed.tools.map((tool) => [tool.name, tool])
      : Object.entries(listed.tools);
    const tools = source
      .filter(([name]) => name === "runtime.health" || name === "acp.list" || name.startsWith("mall."))
      .map(([name, tool]) => descriptor(name, name, tool.inputSchema ?? tool.input_schema));
    return {
      version: typeof init?.userAgent === "string" ? init.userAgent.slice(0, 160) : null,
      tools,
      toolCallId: () => String(id + 1),
      close,
      async call(tool, args) {
        const result = await write("mcpServer/tool/call", {
          threadId: thread.id, server: "agentos", tool, arguments: args,
        });
        return unwrap(result.structuredContent ?? result.content ?? result);
      },
    };
  } catch (cause) {
    close();
    throw cause;
  }
}
