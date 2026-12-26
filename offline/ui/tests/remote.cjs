// UI-only IPC contract tests. See tool-center.cjs for the isolated jsdom install.
// Run from offline/ui after npm run build. No local profiles, passwords or network.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const { JSDOM } = require("../node_modules/.tc-check/node_modules/jsdom");
const dom = new JSDOM(fs.readFileSync("dist/index.html", "utf8"), {
  runScripts: "outside-only", pretendToBeVisual: true, url: "http://tauri.localhost",
});
const w = dom.window;
const q = s => w.document.querySelector(s);
const all = s => [...w.document.querySelectorAll(s)];
const text = () => q(".rd-page").textContent;
const wait = () => new Promise(resolve => setTimeout(resolve, 10));
const find = t => all("button").find(b => !b.closest("[hidden]") &&
  (b.textContent === t || b.getAttribute("aria-label") === t));
async function until(predicate, reason) {
  for (let i = 0; i < 160; i++) {
    if (predicate()) return;
    await wait();
  }
  assert.fail(reason);
}
async function click(t) {
  const btn = typeof t === "string" ? find(t) : t;
  assert(btn && !btn.disabled, "Unavailable button " + t);
  btn.click();
  await wait();
}
async function fill(selector, value) {
  const el = q(selector);
  assert(el);
  Object.getOwnPropertyDescriptor(w.HTMLInputElement.prototype, "value").set.call(el, value);
  el.dispatchEvent(new w.Event("input", { bubbles:true }));
  await wait();
}
const actions = [];
let nodes = [];
let copied = "";
let outcome = "READY";
let spacesInstalled;
let slots;
let delay;
let fail;
const secret = "synthetic-secret";
let expected = {};
let nextID = 1;
function service(id, key) {
  return { command: "C:\\AgentOS Studio\\app.exe", args: ["--remote-mcp", id, key] };
}
w.scrollTo = () => {};
w.HTMLDialogElement.prototype.showModal = function () { this.open = true; };
Object.defineProperty(w.navigator, "clipboard", { value: { writeText: async v => { copied = v; } } });
w.__TAURI_INTERNALS__ = {
  invoke: async (name, params) => {
    if (name === "control") return "{}";
    assert.equal(name, "remote_control");
    const { action, id, node, password, remember } = params.request;
    actions.push(action);
    assert.equal(password, expected.password);
    assert.equal(remember, expected.remember);
    expected = {};
    if (delay) await delay;
    if (fail) throw fail;
    const selected = nodes.find(n => n.id === id);
    if (action === "save") {
      const id = node.id ?? "unit-" + nextID++;
      assert(!("connections" in node));
      assert(!("hasCredential" in node));
      const connections = Object.fromEntries(["openapi","calculator","editor","workspaces"].map(k => [k, service(id,k)]));
      const saved = { ...node, id, hasCredential:false, connections };
      nodes = node.id ? nodes.map(n => n.id === id ? saved : n) : [saved, ...nodes];
    } else if (action === "remove") {
      nodes = nodes.filter(n => n.id !== id);
    } else if (action === "forget") {
      selected.hasCredential = false;
    } else if (action === "probe" || action === "verify") {
      if (remember && password && outcome !== "FAILED") selected.hasCredential = true;
      selected.last = {
        id, checkedAt: "2026-01-02T04:00:00Z", ssh: outcome !== "FAILED",
        outcome, os: "Fedora", arch: "x86_64", kernel: "6.9", ntp:"no",
        cpu: 12, memoryMiB: 32768, freeMiB: 640,
        installed: { openapi: true, desktop: true, editor: true, workspaces: spacesInstalled },
        workspaces: slots && {...slots},
        checks: action === "verify" ? ["openapi","calculator","editor",...(spacesInstalled ? ["workspaces"] : [])].map((key, i) => ({
          service:key, version: i === 3 ? slots?.version ?? "0.4.1" : "0.4.0", tools:[2,5,6,6][i],
          status: i < 2 || outcome === "VERIFIED" ? "PASS" : outcome === "UNKNOWN" ? "UNKNOWN" : "FAILED",
          detail:"<script>ignored</script> " + key,
        })) : [],
        message: "设备报告",
      };
    } else assert.equal(action, "list");
    return JSON.parse(JSON.stringify({nodes, result: selected?.last}));
  },
};

async function add(name, host) {
  await fill("[name=name]", name);
  await fill("[name=user]", "operator");
  await fill("[name=host]", host);
  await click("填入标准目录");
  assert.equal(q("[name=root]").value, "/home/operator/.local/share/agentos/node-046");
  await click("保存设备");
  await until(() => q(".rd-page .profile-head h2")?.textContent === name, "Node selection");
}
async function test() {
  w.eval(fs.readFileSync("dist/studio.js", "utf8"));
  await until(() => find("远程设备"), "navigation");
  assert.deepEqual(actions, []);
  await click("远程设备");
  await until(() => q(".rd-form"), "empty form");
  assert.deepEqual(actions, ["list"]);
  assert.equal(q("[name=port]").value, "22");
  await add("第一台", "192.0.2.1");
  assert.match(text(), /SSH 未检查/);
  await click("检查连接");
  for (const s of ["SSH 已连通","32.0 GiB","640 MiB","12 逻辑核","未同步","已安装","未验证"])
    assert(text().includes(s), s);
  assert(!text().includes("验证通过"));
  const spaceRow = ".rd-service[data-service=workspaces]";
  assert(!q(".rd-capacity"));
  assert(!q(spaceRow + " button"));
  const input = ".rd-auth input[type=password]";
  await fill(input, secret);
  await click("AI 客户端");
  await click("远程设备");
  assert.equal(q(input).value, "");
  await fill(input, secret);
  expected = { password:secret, remember:false };
  fail = "诊断 " + secret;
  await click("检查连接");
  assert(!text().includes(secret));
  assert(q(".rd-page [role=alert]"));
  assert.equal(q(input).value, "");
  fail = "";
  outcome = "FAILED";
  await click("检查连接");
  assert.match(text(), /SSH 未连通/);
  assert.match(text(), /主机指纹/);
  await fill(input, secret);
  q(".rd-auth input[type=checkbox]").click();
  expected = {password:secret, remember:true};
  let release;
  delay = new Promise(r => { release = r; });
  outcome = "UNKNOWN";
  await click("验证远程 MCP");
  assert.equal(q(input).value, "");
  assert(find("检查连接").disabled);
  assert(find("添加设备").disabled);
  release();
  delay = undefined;
  await until(() => text().includes("结果未知"), "UNKNOWN");
  assert(text().includes("不会自动重复"));
  assert.equal(actions.filter(a => a === "verify").length, 1);
  assert(!w.localStorage.length && !w.sessionStorage.length);
  assert(!q(".rd-page script"));
  assert(!text().includes(secret));
  assert(!q(".rd-auth input[type=checkbox]").checked);
  assert(find("清除凭据"));
  outcome = "PARTIAL";
  await click("验证远程 MCP");
  assert.match(text(), /部分通过/);
  assert.match(text(), /验证失败/);
  outcome = "VERIFIED";
  await click("验证远程 MCP");
  assert.equal(all(".rd-service .pill.good").length, 3);
  const editor = q(".rd-service[data-service=editor]");
  editor.open = true;
  await click(editor.querySelector("button"));
  assert.equal(copied, '[mcp_servers."agentos-unit-1-editor"]\ncommand = "C:\\\\AgentOS Studio\\\\app.exe"\nargs = ["--remote-mcp","unit-1","editor"]');
  spacesInstalled = false;
  await click("检查连接");
  assert(!q(".rd-capacity"));
  assert.match(q(spaceRow).textContent, /其他已安装的服务仍可单独使用/);
  assert(!q(spaceRow + " button"));
  assert(!text().includes("补齐缺失的组件"));
  spacesInstalled = true;
  slots = {version:"0.4.1", capacity:4, active:1, available:3};
  await click("检查连接");
  assert.match(q(".rd-snapshot .rd-capacity").textContent, /已占用 1 \/ 4 · 可用 3/);
  assert(q(".rd-snapshot time"));
  assert.equal(q(".rd-capacity meter").value, 1);
  assert.equal(q(".rd-capacity meter").max, 4);
  assert(!q(".rd-browser"));
  assert.match(q(".rd-capacity").textContent, /需要 0\.4\.2 或 0\.4\.6 节点/);
  assert.match(q(spaceRow + " summary").textContent, /0\.4\.1.*未验证/);
  slots.active = 4;
  slots.available = 0;
  await click("刷新设备列表");
  assert.match(q(".rd-capacity").textContent, /可用 3/);
  await click("验证远程 MCP");
  assert.match(q(".rd-capacity").textContent, /已满/);
  assert.equal(all(".rd-service .pill.good").length, 4);
  assert.match(q(spaceRow + " summary").textContent, /6 个工具验证通过/);
  q(spaceRow).open = true;
  for (const tool of ["open", "list", "tools", "call", "close", "status"])
    assert(q(spaceRow + " .rd-guide").textContent.includes("workspace." + tool));
  await click(q(spaceRow + " button"));
  assert.equal(copied, '[mcp_servers."agentos-unit-1-workspaces"]\ncommand = "C:\\\\AgentOS Studio\\\\app.exe"\nargs = ["--remote-mcp","unit-1","workspaces"]');
  assert(!copied.includes(secret));
  slots = {version:"0.4.1", capacity:4, active:0, available:4};
  await click("检查连接");
  assert.match(q(".rd-capacity").textContent, /已占用 0 \/ 4 · 可用 4/);
  slots.active = 1;
  await click("检查连接");
  assert(!q(".rd-capacity"));
  assert.match(text(), /工作空间容量未知/);
  slots = undefined;
  await click("检查连接");
  assert.match(text(), /工作空间容量未知/);
  slots = {version:"0.4.2", capacity:4, active:0, available:4};
  await click("检查连接");
  assert.match(text(), /浏览器配置未知/);
  slots.browser = {version:"0.4.2", installed:false, configuredOrigins:0};
  await click("检查连接");
  assert.match(q(".rd-browser").textContent, /组件未安装.*未配置来源/);
  assert.match(q(".rd-browser").textContent, /Chromium.*Playwright/);
  slots.browser.installed = true;
  await click("检查连接");
  assert.match(q(".rd-browser").textContent, /组件已安装.*未配置来源/);
  assert.match(q(".rd-browser").textContent, /尚不能打开网页/);
  assert.match(q(".rd-browser details").textContent, /browser\/origins\.json/);
  slots.browser.configuredOrigins = 2;
  await click("验证远程 MCP");
  assert.equal(all(".rd-service").length, 4);
  assert(!q(".rd-service[data-service=browser]"));
  assert.match(q(".rd-browser").textContent, /已配置 2 个来源/);
  assert.match(q(".rd-browser").textContent, /未测试网站访问或登录/);
  assert.match(q(spaceRow+" summary").textContent, /0\.4\.2.*6 个工具验证通过/);
  assert.match(q(spaceRow+" .rd-guide").textContent, /浏览器（browser）/);
  for (const tool of ["open", "observe", "fill", "select", "invoke"])
    assert(q(".rd-browser details").textContent.includes("browser." + tool));
  assert(!q(".rd-browser").textContent.includes("验证通过"));
  slots.browser.configuredOrigins = -1;
  await click("检查连接");
  assert(!q(".rd-browser"));
  assert.match(text(), /浏览器配置未知/);
  await click("清除凭据");
  await click("确认清除");
  assert(!find("清除凭据"));
  await click("添加设备");
  await add("第二台", "192.0.2.2");
  assert.equal(nodes.length, 2);
  await click("编辑设备");
  await fill("[name=name]", "改名");
  await click("保存设备");
  assert.equal(nodes.length, 2);
  assert.equal(q(".rd-page .profile-head h2").textContent,"改名");
  await click("移除设备");
  await click("取消");
  assert.equal(nodes.length, 2);
  await click("移除设备");
  await click("确认移除");
  assert.equal(nodes.length, 1);
  assert.equal(q(".rd-page .profile-head h2").textContent,"第一台");
  delete nodes[0].connections.workspaces;
  await click("刷新设备列表");
  assert.equal(actions.at(-1), "list");
  assert.equal(all(".rd-service").length, 3);
  assert(!q(spaceRow));
  console.log("remote UI passed: list, add/edit/remove, probe/verify, UNKNOWN, credentials, TOML, isolated state, capacity snapshots, full/idle/unavailable, legacy nodes, workspaces guide, managed browser setup and origins");
}
test().catch(e => {console.error(e); process.exitCode = 1;}).finally(() => w.close());
