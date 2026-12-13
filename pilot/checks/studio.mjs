// Exercise the built desktop application's own local WebView with an isolated test profile.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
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
const diagnosticsOnly = process.argv.includes("--diagnostics-only");
const checkCe = diagnosticsOnly && process.argv.includes("--ce-lab");
const environmentOnly = diagnosticsOnly || process.argv.includes("--environment-only");
const environmentV2 = process.argv.includes("--environment-v2");
const environmentV21 = process.argv.includes("--environment-v2.1");
const checkEnvironment = !diagnosticsOnly && (environmentOnly || process.argv.includes("--environment"));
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
async function until(fn, timeoutMs = 30000) {
  const end = Date.now() + timeoutMs;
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
  evaluate("[...document.querySelectorAll('h1')].find(h=>h.getClientRects().length)?.innerText===" + JSON.stringify(text));
const contains = (selector, text) =>
  evaluate(
    "document.querySelector(" +
      JSON.stringify(selector) +
      ")?.innerText.includes(" +
      JSON.stringify(text) +
      ")",
  );
async function screenshot(file) {
  await delay(290);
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
  }, 60000);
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
  if (!environmentOnly) await until(() => contains(".sidebar-footer", "服务已就绪"));
  assert.ok(!(await contains(".sidebar-nav", "采购任务")));
  const palette = await evaluate(`(() => {
    const current = document.querySelector(".sidebar-nav [aria-current='page']");
    const primary = document.querySelector(".profile-body .primary");
    const warning = document.createElement("div");
    warning.className = "notice warn";
    document.body.append(warning);
    const values = {
      navigation: getComputedStyle(current).color,
      navigationBackground: getComputedStyle(current).backgroundColor,
      primary: getComputedStyle(primary).backgroundColor,
      warning: getComputedStyle(warning).backgroundColor,
    };
    warning.remove();
    return values;
  })()`);
  assert.equal(palette.navigation, "rgb(40, 83, 152)");
  assert.equal(palette.navigationBackground, "rgb(237, 243, 252)");
  assert.equal(palette.primary, "rgb(29, 29, 29)");
  assert.equal(palette.warning, "rgb(255, 247, 233)");
  await screenshot("mcp-console.png");

  if (!environmentOnly) {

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
  }


  if (diagnosticsOnly) {
    await until(() => click("底层诊断"));
    await until(() => heading("底层诊断"));
    await until(() => click("仅 Windows"));
    await until(() => click("运行自检"));
    await until(() => evaluate("document.querySelector('.diagnostics').getAttribute('aria-busy')==='false'"));
    const filePath = () => evaluate("document.querySelector('.diag-path')?.textContent");
    const windowsPath = await until(filePath);
    const windowsReport = JSON.parse(await readFile(windowsPath, "utf8"));
    assert.equal(windowsReport.target, "windows");
    assert.equal(windowsReport.results.length, 5);
    await writeFile(join(outputDir, "windows-report.json"), JSON.stringify(windowsReport, null, 2));
    await until(() => click("全部自检"));
    assert.ok(await contains(".diag-scope", "AgentOS-Research-025"));
    assert.ok(!(await filePath()), "A changed scope must not show the previous report as current");
    await until(() => click("运行自检"));
    const path = await until(async () => {
      const name = await filePath();
      return name && name !== windowsPath ? name : false;
    }, 140000);
    const report = JSON.parse(await readFile(path, "utf8"));
    assert.equal(report.target, "all");
    assert.equal(report.studioVersion, "0.2.7");
    assert.equal(report.results.length, 9);
    await writeFile(join(outputDir, "diagnostics-report.json"), JSON.stringify(report, null, 2));
    await screenshot("diagnostics.png");
    for (const row of report.results) {
      const expected = ["cheat-engine", "ce-community", "cescan"].includes(row.id)
        ? "license_review_required" : "ready";
      assert.equal(row.status, expected, JSON.stringify(row));
      if (row.id === "ce-community" || row.id === "cescan") {
        assert.match(row.summary, /1\.3\.1 发行包哈希一致/);
      }
      const selector = '.diag-list [data-component="' + row.id + '"]';
      assert.equal(await evaluate("document.querySelector(" + JSON.stringify(selector) + ").dataset.status"), expected);
    }
    const stored = await cdp("Runtime.evaluate", {
      expression: "window.__TAURI_INTERNALS__.invoke('diagnostics_latest')",
      awaitPromise: true, returnByValue: true,
    });
    assert.deepEqual(stored.result.value.report, report);
    await until(() => click("检查安装环境"));
    await until(() => heading("环境与组件"));
    await until(() => click("技术研究"));
    await until(() => click("打开底层诊断"));
    assert.equal(await filePath(), path);
    await cdp("Emulation.setDeviceMetricsOverride", { width: 800, height: 580, deviceScaleFactor: 1, mobile: false });
    assert.ok(await evaluate("document.documentElement.scrollWidth <= innerWidth"));
    await screenshot("diagnostics-compact.png");
    await cdp("Emulation.clearDeviceMetricsOverride");
    if (checkCe) {
      await until(() => click("CE 实验"));
      await until(() => heading("CE 实验"));
      await until(() => evaluate("document.querySelector('.ce-lab')?.getAttribute('aria-busy')==='false'"));
      const readCePath = () => evaluate("document.querySelector('.ce-folder')?.dataset.report");
      const previous = await readCePath();
      await evaluate("document.querySelector('.ce-help summary').click()");
      await until(() => click("准备 Linux 依赖"));
      await until(() => contains(".ce-feedback", "37 个 Debian 依赖包"), 190000);
      await evaluate("document.querySelector('.ce-help summary').click()");
      await until(() => click("运行实验"));
      const savedCe = await until(async () => {
        const candidate = await readCePath();
        return candidate && candidate !== previous ? candidate : false;
      }, 75000);
      const ce = JSON.parse(await readFile(savedCe, "utf8"));
      await writeFile(join(outputDir, "ce-report.json"), JSON.stringify(ce, null, 2));
      await screenshot("ce-lab.png");
      assert.equal(ce.studioVersion, report.studioVersion);
      assert.equal(ce.target, "ce");
      assert.deepEqual(ce.counts, [8, 3, 1, 1]);
      assert.deepEqual(ce.results.map(r => r.id), ["cheat-engine", "ce-community", "cescan"]);
      assert.ok(["missing", "detected"].includes(ce.results[0].status));
      assert.equal(ce.results[1].status, "ready", JSON.stringify(ce.results[1]));
      assert.equal(ce.results[2].status, "ready", JSON.stringify(ce.results[2]));
      const latest = await cdp("Runtime.evaluate", {
        expression: "window.__TAURI_INTERNALS__.invoke('ce_lab_latest')",
        awaitPromise: true, returnByValue: true,
      });
      const receipt = latest.result.value;
      assert.deepEqual(receipt.report, ce);
      assert.deepEqual(receipt.values, [42, 37, 51, 29]);
      const samples = join(outputDir, "samples");
      await mkdir(samples, { recursive: true });
      let slots = Array.from({length: 64}, (_, i) => i);
      for (let i = 0; i < 4; i++) {
        const name = "0" + (i+1) + ".bin";
        const buf = await readFile(join(receipt.folder, name));
        assert.equal(buf.length, 256);
        slots = slots.filter(s => buf.readUInt32LE(s*4) === receipt.values[i]);
        assert.deepEqual(slots, receipt.candidates[i]);
        assert.equal(slots.length, ce.counts[i]);
        await evaluate("document.querySelectorAll('.ce-steps button')[" + i + "].click()");
        await until(() => contains(".ce-lesson span", slots.map(s => s+1).join("、")));
        assert.equal(await evaluate("document.querySelectorAll('.ce-map .kept').length"), slots.length);
        await writeFile(join(samples, name), buf);
      }
      assert.deepEqual(slots, [0]);
      await writeFile(join(samples, "AgentOS.CT"), await readFile(join(receipt.folder, "AgentOS.CT")));
      await cdp("Emulation.setDeviceMetricsOverride", { width: 800, height: 580, deviceScaleFactor: 1, mobile: false });
      assert.ok(await evaluate("document.documentElement.scrollWidth <= innerWidth"));
      await screenshot("ce-compact.png");
      await cdp("Emulation.clearDeviceMetricsOverride");
      await until(() => click("返回底层诊断"));
      await until(() => heading("底层诊断"));
      assert.equal(await filePath(), path);
      await until(() => click("CE 实验"));
      await until(async () => (await readCePath()) === savedCe);
      await until(() => click("返回底层诊断"));
    }
    assert.deepEqual(pageErrors, []);
  }
  if (checkEnvironment) {
    await until(() => click("环境与组件"));
    await until(() => heading("环境与组件"));
    const mallLab = process.argv.includes("--mall-lab");
    if (mallLab) {
      await until(() => click("Mall 实验"));
      await until(() => click("检查选定配置"));
    } else {
      await until(() => click("检查全部环境"));
    }
    await until(() => contains(".env-categories", "Windows"), 75000);
    await screenshot("environment-manager.png");

    await until(() => click("导出诊断报告"));
    const firstPath = await until(() => evaluate("document.querySelector('.env-export-path')?.textContent"));
    const before = JSON.parse(await readFile(firstPath, "utf8"));
    assert.ok(before.profiles.some((item) => item.id === "core-runtime"));
    assert.ok(before.profiles.some((item) => item.id === "mall-lab"));
    assert.ok(before.distros.length > 0);
    assert.ok(before.checks.some((item) => item.componentId === "java"));
    assert.ok(before.checks.some((item) => item.componentId === "maven"));
    assert.ok(before.checks.every((item) => item.componentId && item.scope && item.status && item.reason));
    if (mallLab) {
      const mustReady = ["mall-distro", "mall-docker", "mall-compose", "mall-gateway", "mall-browser-pack", "mall-playwright", "mall-chromium"];
      for (const id of mustReady) {
        const row = before.checks.find((item) => item.componentId === id);
        assert.equal(row?.status, "ready", JSON.stringify(row));
      }
    }
    if (mallLab) {
      const statuses = new Map();
      for (const row of before.checks.filter((item) => item.requiredBy.includes("mall-lab"))) {
        statuses.set(row.componentId, statuses.get(row.componentId) || row.status === "ready");
      }
      assert.equal(statuses.size, 17);
      assert.deepEqual([...statuses].filter(([, ready]) => !ready), []);
    }
    const scanFile = process.argv.includes("--install-maven") ? "environment-before.json" : "environment-current.json";
    await writeFile(join(outputDir, scanFile), JSON.stringify(before, null, 2) + "\n");

    const allowance = await cdp("Runtime.evaluate", {
      expression: "window.__TAURI_INTERNALS__.invoke('environment_plan', {componentIds:['arbitrary.exe']})",
      awaitPromise: true,
      returnByValue: true,
    });
    assert.equal(allowance.result.value.items.length, 0);
    assert.equal(allowance.result.value.unavailable[0].componentId, "arbitrary.exe");
    if (environmentV2) {
      assert.equal(before.schemaVersion, "agentos.environment.snapshot.v2");
      assert.ok(before.host?.windows && before.host?.cpu && before.host?.ram > 0 && before.host?.webview2);
      assert.equal(before.probeVersion, "agentos-environment-2.0.0");
      assert.ok(before.checks.every((row) => row.lastCheckedAt && row.probeVersion));
      assert.ok(before.profiles.some((entry) => entry.id === "linux-desktop"));
      assert.ok(before.profiles.some((entry) => entry.id === "vm-provider"));
      assert.ok(before.distros.some((entry) => entry.name === "AgentOS-Mall-Reliability-024" && entry.inspected));
      const first = await cdp("Runtime.evaluate", {
        expression: "window.__TAURI_INTERNALS__.invoke('environment_snapshot_list')",
        awaitPromise: true,
        returnByValue: true,
      });
      assert.ok(first.result.value.some((entry) => entry.id === before.snapshotId));
      await until(() => click("开发与构建"));
      await until(() => click("检查选定配置"));
      await until(() => evaluate("document.querySelector('.env-page')?.getAttribute('aria-busy')==='false'"), 150000);
      await until(() => contains(".env-progress", "项必需组件"));
      await until(() => click("导出诊断报告"));
      const secondPath = await until(async () => {
        const path = await evaluate("document.querySelector('.env-export-path')?.textContent");
        return path && path !== firstPath ? path : false;
      });
      const second = JSON.parse(await readFile(secondPath, "utf8"));
      assert.ok(second.snapshotId && second.snapshotId !== before.snapshotId);
      const linker = second.checks.find((row) => row.componentId === "rust-compile" && row.scope === "windows");
      assert.equal(linker?.status, "ready", JSON.stringify(linker));
      const comparison = await cdp("Runtime.evaluate", {
        expression: "window.__TAURI_INTERNALS__.invoke('environment_snapshot_diff', " +
          JSON.stringify({ before: before.snapshotId, after: second.snapshotId }) + ")",
        awaitPromise: true,
        returnByValue: true,
      });
      assert.ok(comparison.result.value.changes.some((row) => row.key === "windows/rust-compile"));
      await writeFile(join(outputDir, "environment-build.json"), JSON.stringify(second, null, 2) + "\n");
      await writeFile(join(outputDir, "environment-snapshot-diff.json"), JSON.stringify(comparison.result.value, null, 2) + "\n");
      const plan = await cdp("Runtime.evaluate", {
        expression: "window.__TAURI_INTERNALS__.invoke('environment_plan', {componentIds:['maven'], distro:null})",
        awaitPromise: true,
        returnByValue: true,
      });
      assert.equal(typeof plan.result.value.id, "string");
      await writeFile(join(outputDir,"environment-dependency-plan.json"),JSON.stringify(plan.result.value,null,2) + "\n");
      await cdp("Runtime.evaluate", {
        expression: "window.__TAURI_INTERNALS__.invoke('environment_cancel', {planId:" + JSON.stringify(plan.result.value.id) + "})",
        awaitPromise: true,
        returnByValue: true,
      });
    }
    if (environmentV21) {
      const guests = ["AgentOS-Env-Debian025", "AgentOS-Env-Fedora025"];
      const guestScope = (name) => "wsl:" + name;
      assert.equal(before.schemaVersion, "agentos.environment.snapshot.v2.1");
      assert.equal(before.scanId, before.snapshotId);
      assert.ok(before.host?.windows && before.host?.cpu && before.host?.ram > 0);
      for (const name of guests) {
        const row = before.distros.find((entry) => entry.name === name);
        assert.equal(row?.stateAtScan, "stopped", JSON.stringify(row));
        assert.equal(row?.probeStatus, "not_checked");
        assert.equal(before.checks.find((entry) => entry.scope === guestScope(name) && entry.componentId === "git")?.status, "not_checked");
      }
      const blocked = await cdp("Runtime.evaluate", {
        expression: "window.__TAURI_INTERNALS__.invoke('environment_scan', {includeStopped:true}).then(()=>false,()=>true)",
        awaitPromise: true,
        returnByValue: true,
      });
      assert.equal(blocked.result.value, true);
      await until(() => click("技术研究"));
      for (const name of guests) {
        assert.equal(await evaluate(
          "(()=>{const label=[...document.querySelectorAll('.env-scan-targets label')].find(label=>label.textContent.includes(" +
          JSON.stringify(name) + ")); if(!label)return false; label.querySelector('input').click();return true})()"
        ), true);
      }
      await until(() => click("启动所选并检查"));
      await until(() => evaluate("document.querySelector('.env-page')?.getAttribute('aria-busy')==='false'"), 150000);
      await until(() => click("导出诊断报告"));
      const chosenPath = await until(async () => {
        const path = await evaluate("document.querySelector('.env-export-path')?.textContent");
        return path && path !== firstPath ? path : false;
      });
      const chosen = JSON.parse(await readFile(chosenPath, "utf8"));
      assert.deepEqual(chosen.selectedDistros, guests);
      assert.deepEqual(chosen.selectedProfiles, ["discovery"]);
      assert.equal(chosen.sourceSnapshotId, before.snapshotId);
      for (const name of guests) {
        const row = chosen.distros.find((entry) => entry.name === name);
        assert.equal(row?.stateAtScan, "stopped", JSON.stringify(row));
        assert.equal(row?.probeStatus, "ready");
        assert.equal(row?.details?.["os-id"], name.includes("Debian") ? "debian" : "fedora");
        assert.equal(chosen.checks.find((entry) => entry.scope === guestScope(name) && entry.componentId === "wsl-distro")?.status, "ready");
        assert.equal(chosen.checks.find((entry) => entry.scope === guestScope(name) && entry.componentId === "maven")?.status, "skipped_by_profile");
      }
      assert.ok(chosen.checks.some((entry) => !entry.scope.startsWith("windows") && entry.status === "not_checked"));
      await writeFile(join(outputDir, "environment-selected-distros.json"), JSON.stringify(chosen, null, 2) + "\n");
      await screenshot("environment-selected-distros.png");
      const comparison = await cdp("Runtime.evaluate", {
        expression: "window.__TAURI_INTERNALS__.invoke('environment_snapshot_diff'," +
          JSON.stringify({before:before.snapshotId, after:chosen.snapshotId}) + ")",
        awaitPromise: true,
        returnByValue: true,
      });
      assert.ok(comparison.result.value.changes.some((row) => row.kind === "skipped_by_profile"));
      assert.ok(!comparison.result.value.changes.some((row) => row.kind === "removed"), "same WSL inventory must preserve component rows across profile selection");
      assert.ok(comparison.result.value.changes.some((row) => row.before?.status === "not_checked"));
      await writeFile(join(outputDir, "environment-snapshot-diff-2.1.json"), JSON.stringify(comparison.result.value, null, 2) + "\n");
      assert.equal(await evaluate(
        "(()=>{const select=[...document.querySelectorAll('.env-actions select')].find(s=>[...s.options].some(o=>o.value===" +
        JSON.stringify(guestScope(guests[0])) + "));if(!select)return false;select.value=" +
        JSON.stringify(guestScope(guests[0])) + ";select.dispatchEvent(new Event('change',{bubbles:true}));return true})()"
      ), true);
      await until(() => evaluate(
        "(()=>{const item=[...document.querySelectorAll('.env-component')].find(item=>item.querySelector('input')&&item.innerText.includes('strace'));if(!item)return false;item.querySelector('input').click();return true})()"
      ));
      await until(() => click("补齐所选组件", true));
      await until(() => contains("[role=dialog],dialog", "以受控管理员权限执行此安装计划"), 100000);
      assert.equal(await evaluate("document.querySelector('.env-dialog .primary')?.disabled"),true);
      await screenshot("environment-root-authorization.png");
      await until(() => click("取消"));
      assert.equal(await evaluate("document.querySelector('.env-dialog')===null"),true);
    }

    if (process.argv.includes("--install-cmake")) {
      await until(() => evaluate(
        "(()=>{const box=document.querySelector('input[aria-label=\"选择补齐 CMake\"]'); if(!box)return false; box.click(); return box.checked})()",
      ));
      await until(() => click("补齐所选组件", true));
      await until(() => contains("[role=dialog],dialog","CMake"));
      assert.ok(await contains("[role=dialog],dialog", "SHA-256"));
      await screenshot("environment-cmake-plan.png");
      await until(() => click("确认并安装", true));
      await until(() => evaluate("document.querySelector('.env-page')?.getAttribute('aria-busy')==='false'"), 600000);
      const result = await cdp("Runtime.evaluate", {
        expression: "window.__TAURI_INTERNALS__.invoke('environment_history')",
        awaitPromise: true,
        returnByValue: true,
      });
      const receipt = result.result.value.find((row) => row.componentId === "cmake" && row.scope === "windows");
      assert.equal(receipt?.status, "READY", JSON.stringify(receipt));
      assert.match(receipt.sha256,/^[a-f0-9]{64}$/u);
      assert.ok(receipt.logs.some((row) => row.exitCode === 0 && /cmake version/i.test(row.stdout)) ||
        /cmake version/i.test(receipt.message));
      await writeFile(join(outputDir,"environment-cmake-install.json"),JSON.stringify(receipt,null,2) + "\n");
      await screenshot("environment-cmake-ready.png");
    }
    if (process.argv.includes("--install-maven")) {
      await until(() => evaluate(
        "(()=>{const special=[...document.querySelectorAll('.env-component input')].find((item)=>/Maven/i.test(item.getAttribute('aria-label'))); if(!special)return false; special.click(); return true})()",
      ));
      await until(() => click("补齐所选组件", true));
      await until(() => contains("[role=dialog],dialog", "Maven"));
      assert.ok(await contains("[role=dialog],dialog", "SHA-256"));
      const planText = await evaluate("document.querySelector('[role=dialog],dialog')?.innerText");
      await writeFile(join(outputDir, "environment-install-plan.txt"), planText + "\n");
      await screenshot("environment-install-plan.png");
      await until(() => click("确认并安装", true));
      await until(() => evaluate("document.querySelector('.env-page')?.getAttribute('aria-busy')==='false'"), 580000);
      const history = await cdp("Runtime.evaluate", {
        expression: "window.__TAURI_INTERNALS__.invoke('environment_history')",
        awaitPromise: true,
        returnByValue: true,
      });
      const receipts = history.result.value;
      for (const id of ["java", "maven"]) {
        const receipt = receipts.find((item) => item.componentId === id);
        assert.ok(receipt && ["READY", "ALREADY_READY"].includes(receipt.status), JSON.stringify(receipt));
        assert.match(receipt.sha256, /^[a-f0-9]{64}$/);
      }
      await writeFile(join(outputDir, "environment-install-history.json"), JSON.stringify(receipts, null, 2) + "\n");
      await until(() => click("导出诊断报告"));
      const afterPath = await until(async () => {
        const path = await evaluate("document.querySelector('.env-export-path')?.textContent");
        return path && path !== firstPath ? path : false;
      });
      const after = JSON.parse(await readFile(afterPath, "utf8"));
      for (const id of ["java", "maven"]) {
        assert.ok(after.checks.some((item) => item.componentId === id &&
          item.scope.toLowerCase().includes("windows") && item.status.toLowerCase() === "ready"));
      }
      await writeFile(join(outputDir, "environment-after.json"), JSON.stringify(after, null, 2) + "\n");
      await screenshot("environment-after-install.png");
    }
  }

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
    exeSha256: createHash("sha256").update(await readFile(exe)).digest("hex"),
    surface: target.url,
    palette,
    liveGatewayHealth: environmentOnly ? null : true,
    codexPreviewWriteRollback: environmentOnly ? null : true,
    preservedUnrelatedConfig: environmentOnly ? null : true,
    deepSeekProfilePreview: environmentOnly ? null : true,
    toolsList: environmentOnly ? null : true,
    purchasePagesAbsent: true,
    compactWidth: 800,
    environmentScanAndExport: checkEnvironment,
    diagnosticsValidated: diagnosticsOnly || null,
    ceLabValidated: checkCe || null,
    environmentV2SnapshotDiff: environmentV2 ? true : null,
    environmentV21MultiDistro: environmentV21 ? true : null,
    environmentApprovedInstall: process.argv.some((arg) => ["--install-maven","--install-cmake"].includes(arg)) ? true : null,
    mallProfilePrivateComponentsReady: process.argv.includes("--mall-lab") ? true : null,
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
