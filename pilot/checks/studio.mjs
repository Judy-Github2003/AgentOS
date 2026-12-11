// Exercise the built desktop application's own local WebView with an isolated test profile.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import {
  mkdir,
  mkdtemp,
  readFile,
  writeFile,
  appendFile,
} from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const [exe, outputDir] = process.argv.slice(2);
assert.ok(exe && outputDir);
await mkdir(outputDir, { recursive: true });
const reservation = createServer();
reservation.listen(0, "127.0.0.1");
await once(reservation, "listening");
const port = reservation.address().port;
await new Promise((resolve) => reservation.close(resolve));
const profile = await mkdtemp(join(tmpdir(), "agentos-studio-test-"));
const config = join(profile, "config.toml");
await writeFile(
  config,
  'model = "fixture-model"\n\n[mcp_servers.keep]\ncommand = "node"\n',
);
const app = spawn(exe, [], {
  windowsHide: true,
  env: {
    ...process.env,
    CODEX_HOME: profile,
    WEBVIEW2_USER_DATA_FOLDER: profile,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
      "--remote-debugging-address=127.0.0.1 --remote-debugging-port=" + port,
  },
});
let socket;
const pageErrors = [];
const pending = new Map();
let seq = 0;
async function until(fn) {
  const end = Date.now() + 30000;
  let cause;
  while (Date.now() < end) {
    if (app.exitCode !== null)
      throw Error("Studio exited with code " + app.exitCode);
    try {
      const result = await fn();
      if (result) return result;
    } catch (e) {
      cause = e;
    }
    await delay(200);
  }
  throw Error("Timed out waiting for Studio. " + (cause?.message ?? ""));
}
async function cdp(method, params) {
  const id = ++seq;
  const promise = new Promise((resolve, reject) =>
    pending.set(id, { resolve, reject }),
  );
  socket.send(JSON.stringify({ id, method, params }));
  return promise;
}
async function evaluate(expression) {
  const r = await cdp("Runtime.evaluate", { expression, returnByValue: true });
  if (r.exceptionDetails) throw Error(r.exceptionDetails.text);
  return r.result.value;
}
const click = (text, partial = false) =>
  evaluate(
    "(()=>{const match=" +
      JSON.stringify(text) +
      ";const b=[...document.querySelectorAll('button')].find(x=>" +
      "(x.getAttribute('aria-label')??x.textContent.trim())===match || (" +
      partial +
      " && x.textContent.trim().startsWith(match)));if(!b||b.disabled)return false;b.click();return true})()",
  );
const heading = (text) =>
  evaluate("document.querySelector('h1')?.innerText===" + JSON.stringify(text));
const contains = (selector, text) =>
  evaluate(
    "document.querySelector(" +
      JSON.stringify(selector) +
      ")?.innerText.includes(" +
      JSON.stringify(text) +
      ")",
  );
async function screenshot(file) {
  const result = await cdp("Page.captureScreenshot", { format: "png" });
  await writeFile(join(outputDir, file), Buffer.from(result.data, "base64"));
}
try {
  const target = await until(async () => {
    const tabs = await (
      await fetch("http://127.0.0.1:" + port + "/json/list")
    ).json();
    return tabs.find(
      (t) =>
        t.type === "page" && /^https?:\/\/tauri\.localhost(?:\/|$)/.test(t.url),
    );
  });
  socket = new WebSocket(target.webSocketDebuggerUrl);
  await once(socket, "open");
  socket.onmessage = (event) => {
    const m = JSON.parse(event.data);
    if (m.method === "Runtime.exceptionThrown")
      pageErrors.push(
        m.params.exceptionDetails.exception?.description ??
          m.params.exceptionDetails.text,
      );
    if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error")
      pageErrors.push(
        m.params.args.map((arg) => arg.description ?? arg.value).join(" "),
      );
    const job = pending.get(m.id);
    if (!job) return;
    pending.delete(m.id);
    if (m.error) job.reject(Error(m.error.message));
    else job.resolve(m.result);
  };
  await cdp("Runtime.enable", {});
  await until(() => heading("AI 客户端"));
  await until(() => contains(".profile-body", "config.toml"));
  await until(() => contains(".sidebar-footer", "服务已就绪"));
  assert.ok(!(await contains(".sidebar-nav", "采购任务")));
  const colors =
    await evaluate(`[...document.querySelectorAll("main *, .sidebar *")].flatMap(e => {
    const s=getComputedStyle(e);return [s.color,s.backgroundColor,s.borderColor];
  }).filter(s=>/^rgba?\\(/.test(s)).map(s=>s.match(/\\d+/g).map(Number))`);
  assert.ok(
    colors.every(([r, g, b]) => r === g && g === b),
    "non-monochrome theme",
  );
  await screenshot("mcp-console.png");

  await until(() => click("预览配置"));
  await until(() => contains(".preview", "mcp_servers.agentos"));
  assert.ok(await contains(".preview", 'args = ["relay", "codex"]'));
  await until(() => click("写入配置"));
  await until(() => contains("dialog", "写入 AgentOS MCP 配置"));
  await until(() => click("确认写入"));
  await until(() => contains(".profile-head", "已写入"));
  let saved = await readFile(config, "utf8");
  assert.ok(
    saved.includes("[mcp_servers.keep]") &&
      saved.includes("fixture-model") &&
      saved.includes("[mcp_servers.agentos]"),
  );
  await until(() => click("测试连接"));
  await until(() => contains(".notice.good", "连接测试"));
  await screenshot("mcp-codex-configured.png");
  await appendFile(config, '\n[mcp_servers.extra]\ncommand="node"\n');
  await until(() => click("恢复上一份"));
  await until(() => click("确认恢复"));
  await until(() => contains(".notice.good", "已恢复"));
  saved = await readFile(config, "utf8");
  assert.ok(
    !saved.includes("[mcp_servers.agentos]") &&
      saved.includes("[mcp_servers.keep]") &&
      saved.includes("[mcp_servers.extra]"),
  );

  await until(() => click("DeepSeek Harness", true));
  await until(() => contains(".profile-body", "cordis.patch.yml"));
  await until(() => click("预览配置"));
  await until(() => contains(".preview", "@deepseek-ai/dsh-mcp-client"));

  await until(() => click("AgentOS MCP"));
  await until(() => heading("AgentOS MCP"));
  await until(() => click("读取工具目录"));
  await until(() => contains(".tool-panel", "runtime.health"));
  await screenshot("mcp-tools.png");

  await until(() => click("使用说明"));
  await until(() => heading("使用说明"));
  assert.ok(await contains(".help-panel", "测试连接"));
  await until(() => click("AI 客户端"));
  await until(() => heading("AI 客户端"));
  await cdp("Emulation.setDeviceMetricsOverride", {
    width: 800,
    height: 580,
    deviceScaleFactor: 1,
    mobile: false,
  });
  assert.ok(await evaluate("document.documentElement.scrollWidth<=innerWidth"));

  const evidence = {
    app: await evaluate("document.title"),
    surface: target.url,
    monochrome: true,
    liveGatewayHealth: true,
    codexPreviewWriteRollback: true,
    preservedUnrelatedConfig: true,
    deepSeekProfilePreview: true,
    toolsList: true,
    purchasePagesAbsent: true,
    compactWidth: 800,
  };
  await writeFile(
    join(outputDir, "studio-ui-check.json"),
    JSON.stringify(evidence, null, 2) + "\n",
  );
  console.log(JSON.stringify(evidence));
} catch (error) {
  if (socket?.readyState === WebSocket.OPEN) {
    const body = await evaluate(
      "document.querySelector('#main-content')?.innerText ?? ''",
    );
    console.error(body.slice(0, 1600));
    if (pageErrors.length) console.error(pageErrors);
    await screenshot("studio-diagnostic.png");
  }
  throw error;
} finally {
  socket?.close();
  app.kill();
}
