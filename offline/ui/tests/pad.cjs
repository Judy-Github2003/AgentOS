// UI only. Use the isolated jsdom installation documented in tool-center.cjs.
// Run after npm run build. No Power Automate processes or external requests.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const { JSDOM } = require("../node_modules/.tc-check/node_modules/jsdom");
const dom = new JSDOM(fs.readFileSync("dist/index.html", "utf8"), {
  runScripts: "outside-only", pretendToBeVisual: true, url: "http://tauri.localhost",
});
const w = dom.window;
const d = w.document;
const q = (selector) => d.querySelector(selector);
const page = () => q(".pad-page").textContent;
const button = (label) => Array.from(d.querySelectorAll("button"))
  .find((b) => b.textContent === label && !b.closest("[hidden]"));
async function settle() {
  for (let i = 0; i < 5; i++) await new Promise((res) => setTimeout(res, 14));
}
async function click(label) {
  const b = button(label);
  assert(b && !b.disabled, "missing or disabled " + label);
  b.click();
  await settle();
}
async function input(label, text) {
  const el = q('[aria-label="' + label + '"]');
  assert(el && !el.disabled, "missing or disabled " + label);
  Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value").set.call(el, text);
  el.dispatchEvent(new w.Event("input", { bubbles: true }));
  await settle();
}
const health = {
  installed: true, packageVersion: "11.2.1", cliVersion: "2.1", path: "C:\\Test\\pad-local.exe",
  mcpConnected: true, toolCount: 23, mcpVersion: "2.2", integrationEnabled: false,
  disabledByAdministrator: false, validatorReady: true, actionCount: 102, connectorCount: 31,
  businessVerified: false, studioPath: "C:\\Test\\AgentOS-Studio.exe", advice: "请检查代理集成设置。",
};
const calls = [];
let failure = "", copied = "";
w.scrollTo = () => {};
Object.defineProperty(w.navigator, "clipboard", { value: { writeText: async (v) => { copied = v; } } });
w.__TAURI_INTERNALS__ = {
  invoke: async (cmd, args) => {
    if (cmd === "control") return JSON.stringify({});
    assert.equal(cmd, "pad_center");
    const { action, input } = args;
    calls.push(action);
    if (action === failure) throw "unexpected diagnostic " + input;
    if (action === "status") {
      assert.equal(input, "");
      return { ...health };
    }
    if (action === "search") {
      assert.equal(input, "lookup");
      return { total: 28, items: [{ name: "Lookup", description: "查找内容", syntax: "<script>bad()</script>" }] };
    }
    if (action === "validate") return {
      valid: input === "VALID",
      diagnostics: input === "VALID" ? [] : [{ line: 4, message: "未定义的变量" }],
      executed: false,
    };
    throw "Unexpected action";
  },
};
async function test() {
  w.eval(fs.readFileSync("dist/studio.js", "utf8"));
  await settle();
  assert.deepEqual(calls, []);
  await click("Windows 自动化");
  assert.deepEqual(calls, ["status"]);
  for (const label of ["已连通", "未开启", "未核验", "已就绪", "11.2.1", "2.1", "2.2", "102 个动作", "请检查代理集成设置"]) {
    assert(page().includes(label), label);
  }
  await click("复制 MCP 配置");
  assert.deepEqual(JSON.parse(copied), {
    mcpServers: { "agentos-windows": { command: health.studioPath, args: ["--pad-mcp"] } },
  });
  assert(button("搜索动作").disabled);
  await input("动作关键词", " lookup ");
  await click("搜索动作");
  assert.match(page(), /共 28 项/);
  assert.match(page(), /Lookup/);
  assert.equal(q(".pad-page script"), null);
  failure = "search";
  await click("搜索动作");
  assert(!page().includes("Lookup"));
  assert(q(".pad-page [role=alert]"));
  failure = "";
  await click("脚本校验");
  await input("Robin 脚本", "中".repeat(45000));
  assert(button("校验脚本").disabled);
  assert.match(page(), /超过 128 KiB/);
  await input("Robin 脚本", "INVALID");
  await click("校验脚本");
  assert.match(page(), /第 4 行/);
  assert.match(page(), /未运行流程/);
  await input("Robin 脚本", "VALID");
  assert.doesNotMatch(page(), /第 4 行/);
  await click("校验脚本");
  assert.match(page(), /校验通过，未运行流程/);
  await click("清空");
  assert(button("校验脚本").disabled);
  assert.equal(q(".pad-check textarea").value, "");
  failure = "validate";
  await input("Robin 脚本", "SENSITIVE_INPUT_MUST_NOT_BE_ECHOED");
  await click("校验脚本");
  assert(q(".pad-page [role=alert]"));
  assert.doesNotMatch(page(), /SENSITIVE_INPUT/);
  failure = "";
  await click("AI 客户端");
  assert.equal(q(".pad-check textarea"), null);
  health.disabledByAdministrator = true;
  await click("Windows 自动化");
  await click("脚本校验");
  assert.equal(q(".pad-check textarea").value, "");
  assert.match(page(), /管理员已禁用/);
  failure = "status";
  await click("刷新状态");
  assert.doesNotMatch(page(), /已连通/);
  assert(q(".pad-page [role=alert]"));
  failure = "";
  Object.assign(health, {
    installed: false, disabledByAdministrator: null, mcpConnected: false,
    integrationEnabled: null, validatorReady: false, advice: "请安装桌面客户端。",
  });
  await click("刷新状态");
  assert.match(page(), /未检测到安装/);
  assert.match(page(), /未确认/);
  assert.match(page(), /未连通/);
  assert(button("校验脚本").disabled);
  Object.assign(health, {
    installed: true, mcpConnected: true, integrationEnabled: true, validatorReady: true, advice: "",
  });
  await click("刷新状态");
  assert.match(page(), /已开启/);
  assert.match(page(), /未核验/);
  assert(calls.every((v) => ["status", "search", "validate"].includes(v)));
  console.log(JSON.stringify({ scope: "UI only, simulated PAD IPC", result: "PASS", calls }));
}
test().catch((e) => { console.error(e); process.exitCode = 1; }).finally(() => w.close());
