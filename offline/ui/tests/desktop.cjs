// Front-end contract only. Run from offline/ui after build using the isolated
// jsdom installation in tool-center.cjs. No native applications are contacted.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const { JSDOM } = require("../node_modules/.tc-check/node_modules/jsdom");
const dom = new JSDOM(fs.readFileSync("dist/index.html", "utf8"), {
  url: "http://tauri.localhost", runScripts: "outside-only", pretendToBeVisual: true,
});
const w = dom.window;
const d = w.document;
const q = (selector) => d.querySelector(selector);
const page = () => q(".desktop-page").textContent;
const button = (label) => [...d.querySelectorAll("button")]
  .find(b => b.textContent === label && !b.closest("[hidden]"));
const row = (label) => [...d.querySelectorAll(".da-items button")]
  .find(b => b.querySelector("strong").textContent === label);
async function settle() {
  for (let i = 0; i < 4; i++) await new Promise(resolve => setTimeout(resolve, 12));
}
async function click(target) {
  const b = typeof target === "string" ? button(target) : target;
  assert(b && !b.disabled, "missing or disabled " + target);
  b.click();
  await settle();
}
async function input(selector, value) {
  const control = q(selector);
  assert(control && !control.disabled, "missing or disabled " + selector);
  Object.getOwnPropertyDescriptor(Object.getPrototypeOf(control), "value").set.call(control, value);
  control.dispatchEvent(new w.Event(control.tagName === "SELECT" ? "change" : "input", { bubbles: true }));
  await settle();
}
const windows = [
  { id: 10, app: "Alpha.exe", title: "Alpha", key: "window_a" },
  { id: 11, app: "Beta.exe", title: "Beta", key: "window_b" },
];
const controls = [
  ["Option", "toggle", false], ["Folder", "expand", true], ["Tab", "select", false],
  ["Commit", "invoke", null], ["Twin", "invoke", null], ["Twin", "invoke", null],
  ["<script>bad()</script>", "guide", null], ["Disabled", "toggle", true], ["Mixed", "toggle", null],
].map(([label,action,value], i) => ({
  label, action, value, ref: i.toString(16).repeat(64), enabled: label !== "Disabled",
  ambiguous: label === "Twin", role: action === "toggle" ? "复选框" : "按钮",
}));
const studioPath = "C:\\Test\\AgentOS-Studio.exe";
let session = null, sequence = 0, copied, failure, truncated = false, next = "verified", finish;
const calls = [], writes = [];
w.scrollTo = () => {};
Object.defineProperty(w.navigator, "clipboard", { value: { writeText: async value => { copied = value; } } });
w.__TAURI_INTERNALS__ = {
  invoke: async (cmd, payload) => {
    if (cmd === "control") return JSON.stringify({});
    assert.equal(cmd, "desktop_center");
    const { action, args } = payload;
    assert(args && typeof args === "object");
    calls.push(action);
    if (failure?.action === action) throw failure.code;
    switch (action) {
      case "status": return { ...(session || { bound: false }), studioPath };
      case "list": return { windows };
      case "bind": {
        const target = windows.find(t => t.id === args.id && t.key === args.key);
        assert(target);
        session = { bound: true, session: "session_" + ++sequence, id: target.id, app: target.app, allowActions: args.allowActions };
        return session;
      }
    }
    assert.equal(args.session, session?.session);
    switch (action) {
      case "observe": return { ...session, visited: 23, truncated, controls: controls.map(c => ({...c})) };
      case "guide": assert.equal(args.ref, controls[0].ref); return { status: "shown", changed: false };
      case "compare": return { version: "1.4.1", controls: 7, roles: { button: 7 }, complete: false };
      case "run": {
        assert.equal(args.steps.length, 1);
        assert.match(args.operation, /^[a-f0-9-]{36}$/);
        assert(!writes.some(w => w.operation === args.operation));
        writes.push(JSON.parse(JSON.stringify(args)));
        if (next === "pending") return new Promise(resolve => { finish = resolve; });
        const step = args.steps[0];
        if (next === "verified" && Object.hasOwn(step,"desired")) {
          controls.find(c => c.ref === step.ref).value = step.desired;
        }
        return { status: next, steps: [{ dispatched: true, outcome: next === "verified" ? "control_verified" : "UNKNOWN" }] };
      }
      case "stop": session = null; return { status: "stopped", bound: false };
      default: throw Error("unexpected command " + action);
    }
  },
};
async function test() {
  w.eval(fs.readFileSync("dist/studio.js", "utf8"));
  await settle();
  assert.deepEqual(calls, []);
  await click("桌面助手");
  assert.deepEqual(calls, ["status", "list"]);
  assert(button("连接窗口").disabled);
  assert(!q(".da-permission input").checked);
  await input(".da-pick select", windows[0].key);
  await click(q(".da-permission input"));
  assert(q(".da-permission input").checked);
  await input(".da-pick select", windows[1].key);
  assert(!q(".da-permission input").checked);
  await click("连接窗口");
  assert.equal(session.allowActions, false);
  assert.deepEqual(calls.slice(-2), ["bind","observe"]);
  assert.match(page(), /AI 仅可查看/);
  assert(!q(".desktop-page script"));
  assert(row("Twin").disabled);
  await click("复制 MCP 配置");
  assert.deepEqual(JSON.parse(copied), {
    mcpServers: { "agentos-desktop": { command: studioPath, args: ["--desktop-mcp"] } },
  });
  await click(row("Disabled"));
  assert(!q(".da-execute"));
  await click(row("Mixed"));
  assert(!q(".da-execute"));
  await input(".da-filter input", "Option");
  assert(!row("Twin"));
  await click(row("Option"));
  await click("指给我看");
  assert.equal(writes.length, 0);
  assert.match(page(), /已标记/);
  failure = { action: "guide", code: "target_obscured" };
  await click("指给我看");
  assert.match(page(), /遮挡/);
  failure = null;
  await click("勾选「Option」");
  assert.deepEqual(writes[0].steps, [{ ref: controls[0].ref, desired: true }]);
  assert.match(page(), /控件变化已核验/);
  assert.match(page(), /业务结果需在目标应用中另行确认/);
  await input(".da-filter input", "");
  await click(row("Folder"));
  await click("收起「Folder」");
  assert.deepEqual(writes[1].steps, [{ ref: controls[1].ref, desired: false }]);
  await click(row("Tab"));
  await click("选中「Tab」");
  assert.deepEqual(writes[2].steps, [{ ref: controls[2].ref, desired: true }]);
  await click(row("Commit"));
  assert(button("点击「Commit」").disabled);
  await input(".da-execute input","Option");
  assert(button("点击「Commit」").disabled);
  await input(".da-execute input","记".repeat(65));
  assert(button("点击「Commit」").disabled);
  await input(".da-execute input"," Receipt ");
  next = "UNKNOWN";
  await click("点击「Commit」");
  assert.deepEqual(writes[3].steps, [{ ref: controls[3].ref, expect: "Receipt" }]);
  assert.match(page(), /UNKNOWN/);
  assert.match(page(), /不会自动重试/);
  assert(!q(".da-items"));
  assert.equal(writes.length, 4);
  truncated = true;
  await click("刷新控件");
  assert(row("Option").disabled);
  assert.match(page(), /部分控件/);
  assert(!calls.includes("compare"));
  await click("开始只读对照");
  assert.match(page(), /1\.4\.1/);
  assert.match(page(), /按钮 7/);
  assert.match(page(), /仅部分可读/);
  truncated = false;
  failure = { action: "observe", code: "DO_NOT_ECHO_SECRET" };
  await click("刷新控件");
  assert(q(".desktop-page [role=alert]"));
  assert.doesNotMatch(page(), /DO_NOT_ECHO_SECRET/);
  failure = null;
  await click("停止并断开");
  assert(!session);
  await input(".da-pick select", windows[0].key);
  await click(q(".da-permission input"));
  await click("连接窗口");
  assert(session.allowActions);
  await click("AI 客户端");
  assert(!q(".desktop-page"));
  await click("桌面助手");
  assert.deepEqual(calls.slice(-2), ["status","observe"]);
  assert.match(page(), /已允许 AI 操作/);
  next = "pending";
  await click(row("Option"));
  await click("取消勾选「Option」");
  assert(finish);
  assert(button("刷新控件").disabled);
  await click("停止并断开");
  assert(!session);
  assert.match(page(), /已发出的操作可能生效/);
  finish({ status:"verified", steps:[{ outcome:"control_verified", dispatched:true }] });
  await settle();
  assert(!q(".da-items"));
  assert.doesNotMatch(page(), /控件变化已核验/);
  assert.equal(writes.length, 5);
  console.log(JSON.stringify({ scope: "UI only, simulated desktop IPC", result: "PASS", calls }));
}
test().catch(e => { console.error(e); process.exitCode=1; }).finally(() => w.close());
