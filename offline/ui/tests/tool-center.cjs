// Run from offline/ui after npm run build. The tests use a separate jsdom installation.
// npm install --prefix node_modules/.tc-check --ignore-scripts --no-save --package-lock=false jsdom@31.3.0
// node tests/tool-center.cjs
// Only UI behaviour is exercised. The IPC fixture is deliberately absent from the build.

const fs = require("node:fs");
const assert = require("node:assert/strict");
const { JSDOM } = require("../node_modules/.tc-check/node_modules/jsdom");
const dom = new JSDOM(fs.readFileSync("dist/index.html", "utf8"), {
  runScripts: "outside-only",
  pretendToBeVisual: true,
  url: "http://tauri.localhost",
});
const { window: w } = dom,
  { document: d } = w;
// Under CPU contention a single sleep may finish before the next React effect.
async function settle(ms) {
  for (let i = 0; i < 4; i++)
    await new Promise((res) => setTimeout(res, Math.ceil(ms / 4)));
}
const q = (s) => d.querySelector(s);
const buttons = () =>
  [...d.querySelectorAll(".tool-center button")].map((b) => b.textContent);
const btn = (t) =>
  [...d.querySelectorAll(".tool-center button")].find(
    (b) => b.textContent === t,
  );
const click = async (t) => {
  const b = btn(t);
  assert(b, t + " missing. " + buttons());
  assert(!b.disabled);
  b.click();
  await settle(35);
};
const input = async (s, v) => {
  const e = q(s);
  Object.getOwnPropertyDescriptor(
    w.HTMLInputElement.prototype,
    "value",
  ).set.call(e, v);
  e.dispatchEvent(new w.Event("input", { bubbles: true }));
  await settle(30);
};
const calls = [];
let fail = false,
  pause = null,
  hold = false;
const common = {
  category: "浏览器",
  purpose: "test",
  environment: "本机",
  path: "C:\\a.exe",
  version: "front 1 / back 2",
  installed: "已安装",
  running: "运行中",
  connection: "已连接",
  mcp: "已通过",
  business: "部分核验",
  details: ["第一项", "第二项"],
  advice: "核对第二项",
  managed: false,
  owned: false,
  configurable: true,
};
const items = [
  { ...common, id: "a", name: "A" },
  {
    ...common,
    id: "b",
    name: "B",
    managed: true,
    owned: false,
    category: "其它",
    business: "UNKNOWN",
    configurable: false,
  },
  {
    ...common,
    id: "c",
    name: "C",
    managed: true,
    owned: false,
    category: "其它",
    running: "未启动",
    connection: "未连接",
    mcp: "未实调",
    business: "未验证",
  },
];
w.scrollTo = () => {};
w.__TAURI_INTERNALS__ = {
  invoke: async (cmd, args) => {
    if (cmd !== "tool_center") return JSON.stringify({});
    const { action, id, path } = args;
    calls.push([action, id, path]);
    if (fail) throw "连接中断";
    if (hold) await new Promise((res) => (pause = res));
    assert.equal("string", typeof path);
    assert.equal("string", typeof id);
    const t = items.find((t) => t.id === id);
    if (action === "save") t.path = path;
    if (action === "reset") t.path = common.path;
    if (action === "start") {
      t.running = "运行中";
      t.owned = true;
    }
    if (action === "stop") {
      t.running = "已停止";
      t.owned = false;
    }
    return structuredClone({
      items,
      updated: "2026-12-13",
      logs: ["检查日志"],
      message: "",
    });
  },
};
async function main() {
  w.eval(fs.readFileSync("dist/studio.js", "utf8"));
  await settle(90);
  assert.equal(calls.length, 0);
  q('[aria-label="工具管理"]').click();
  await settle(80);
  assert.deepEqual(calls, [["scan", "", ""]]);
  assert.deepEqual(
    [...d.querySelectorAll(".tc-stages dd")].map((e) => e.textContent),
    ["已安装", "运行中", "已连接", "已通过", "部分核验"],
  );
  assert.match(q(".tc-info").textContent, /仅部分/);
  assert.match(q(".tc-info").textContent, /front 1 \/ back 2/);
  assert(!btn("启动") && !btn("停止"));
  await click("脱敏日志");
  assert.equal(q("#tc-logs").hidden, false);
  assert.match(q("#tc-logs").textContent, /检查日志/);
  await click("配置路径");
  assert(btn("测试连接").disabled);
  await input("#tc-path", "C:\\custom\\a.exe");
  assert(!btn("保存路径").disabled);
  await click("保存路径");
  assert.deepEqual(calls[1], ["save", "a", "C:\\custom\\a.exe"]);
  assert.equal(calls.length, 2);
  assert.match(q(".tc-meta").textContent, /custom/);
  await click("测试连接");
  assert.deepEqual(calls[2], ["test", "a", ""]);
  await click("配置路径");
  await click("恢复默认路径");
  assert.deepEqual(calls[3], ["reset", "a", ""]);
  assert(!q(".tc-meta").textContent.includes("custom"));
  await input("input[type=search]", "missing");
  assert(btn("清除筛选"));
  await click("清除筛选");
  const sel = q("select[aria-label=工具分组]");
  sel.value = "其它";
  sel.dispatchEvent(new w.Event("change", { bubbles: true }));
  await settle(35);
  assert.equal(q(".tc-info h2").textContent, "B");
  assert.match(q(".tc-info").textContent, /业务结果未知/);
  assert(!btn("配置路径") && !btn("启动") && !btn("停止"));
  await input("input[type=search]", "c");
  assert.equal(q(".tc-info h2").textContent, "C");
  await click("启动");
  assert.deepEqual(calls[4], ["start", "c", ""]);
  assert(btn("停止") && !btn("启动"));
  await click("停止");
  assert.deepEqual(calls[5], ["stop", "c", ""]);
  assert(btn("启动") && !btn("停止"));
  fail = true;
  await click("测试连接");
  assert.match(q(".tool-center [role=alert]").textContent, /连接中断/);
  assert.match(q(".tool-center [role=alert]").textContent, /保留上次/);
  assert(btn("启动").disabled);
  fail = false;
  hold = true;
  await click("刷新");
  assert(btn("测试连接").disabled);
  assert(btn("刷新中").disabled);
  pause();
  await settle(35);
  assert.equal(q(".tool-center [role=alert]"), null);
  assert(!btn("测试连接").disabled);
  q('[aria-label="使用说明"]').click();
  await settle(30);
  q('[aria-label="工具管理"]').click();
  await settle(30);
  assert.deepEqual(calls.slice(-2), [
    ["test", "c", ""],
    ["scan", "", ""],
  ]);
  assert.equal(calls.length, 8);
  assert.equal(q(".tc-info h2").textContent, "C");
  console.log(
    JSON.stringify({
      scope: "UI only, simulated Tauri IPC",
      result: "PASS",
      bundleSha256: require("node:crypto")
        .createHash("sha256")
        .update(fs.readFileSync("dist/studio.js"))
        .digest("hex"),
      calls,
    }),
  );
}
main()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => dom.window.close());
