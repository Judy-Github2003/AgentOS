// Simulate the Tauri boundary only. No OS dialog, network or real MCP client.
const fs = require("node:fs");
const assert = require("node:assert/strict");
const { JSDOM } = require("../node_modules/.tc-check/node_modules/jsdom");
const dom = new JSDOM(fs.readFileSync("dist/index.html", "utf8"), {
  url: "http://tauri.localhost", runScripts: "outside-only", pretendToBeVisual: true,
});
const w = dom.window;
const q = s => w.document.querySelector(s);
const button = text => [...w.document.querySelectorAll("button")].find(
  b => !b.closest("[hidden]") && b.textContent === text,
);
const wait = () => new Promise(r => setTimeout(r, 12));
async function until(predicate, hint) {
  for (let i = 0; i < 150; i++) {
    if (predicate()) return;
    await wait();
  }
  assert.fail(hint);
}
async function click(text) {
  const b = button(text);
  assert(b && !b.disabled, "missing button " + text);
  b.click();
  await wait();
}
async function edit(path) {
  const input = q(".sp-business input");
  Object.getOwnPropertyDescriptor(w.HTMLInputElement.prototype, "value").set.call(input, path);
  input.dispatchEvent(new w.Event("input", { bubbles: true }));
  await wait();
}
const file = "C:\\路径 含空格\\工具包.json";
const digest = "f".repeat(64);
const command = "C:\\Program Files\\AgentOS\\AgentOS-Business.exe";
const config = { mcpServers: { "agentos-business": {
  command, args: ["serve", "--pack", file, "--digest", digest],
}}};
const pack = {
  schema: "agentos.business.v1", title: "合成服务", version: "2.0", origin: "http://127.0.0.1:12345",
  spec_sha256: "a".repeat(64),
  tools: [
    { name: "lookup", description: "<img src=x>", path: "/items", auth: false,
      method: "GET", inputSchema: { properties: {}, required: [] } },
    { name: "change", description: "编辑", path: "/items/{id}", auth: true,
      method: "PATCH", inputSchema: {
        properties: {
          path_id: { type: "integer", description: "记录编号" },
          _execute: { type: "boolean", description: "确认写入" },
          _operation: { type: "string", description: "业务操作号" },
        },
        required: ["path_id", "_operation"],
      } },
  ],
};
const observed = {
  schema: "agentos.observed.v1", title: "隔离操作", version: "0.5.0", origin: pack.origin,
  evidence_sha256: "b".repeat(64), loginStepCount: 3,
  tools: [
    { name: "record.read", description: "查看记录", write: false, stepCount: 2,
      inputSchema: { properties: {}, required: [] } },
    { name: "record.add", description: "<img src=x>", write: true, stepCount: 4,
      inputSchema: {
        properties: {
          title: { type: "string", description: "标题" },
          _operation: { type: "string", description: "业务操作号" },
          _execute: { type: "boolean", description: "确认写入" },
        },
        required: ["title", "_operation"],
      } },
  ],
};
let selectedPack = pack;
let copied = "";
let selected = file;
let missing = false;
let generatedRequest;
let save = "cancel";
const imported = {
  title: "测试", version: "1", format: "OpenAPI 3.0", warnings: [],
  sourceSha256: pack.spec_sha256,
  operations: [
    { id: "lookup", method: "GET", path: "/items", auth: [], risk: "read", params: [
      { name: "count", kind: "integer", location: "query", required: false },
      { name: "tags", kind: "array", location: "query", required: false },
    ] },
    { id: "change", method: "PATCH", path: "/items/{id}", auth: ["Bearer"], risk: "write", params: [
      { name: "id", kind: "integer", location: "path", required: true },
      { name: "text", kind: "string", location: "body", required: false },
    ] },
    { id: "delete", method: "DELETE", path: "/items", auth: [], risk: "delete", params: [] },
  ],
};
const calls = [];
w.scrollTo = () => {};
Object.defineProperty(w.navigator, "clipboard", { value: { writeText: async text => { copied = text; } } });
w.__TAURI_INTERNALS__ = {
  invoke: async (name, params) => {
    if (name === "control") return "{}";
    calls.push(name);
    if (name === "discover_api") return imported;
    if (name === "generate_business_pack") {
      generatedRequest = JSON.parse(JSON.stringify(params.request));
      if (save === "failed") throw "已有文件不会被覆盖";
      return save === "cancel" ? null : { file, digest, pack, config };
    }
    if (name === "choose_business_pack") return selected;
    if (name === "review_business_evidence") return {schema:"agentos.review.v1",eventCount:3,config:{mcpServers:{"agentos-review":{}}},rows:[{operation:"a",requests:["b"],entity:"合成单据",expected:"14",status:"RECONCILED",sources:["desktop","ledger"],reasons:["DISPATCH_UNKNOWN"]}]};
    assert.equal(name, "preview_business_pack");
    if (params.path !== file) throw "请选择本机磁盘上的 JSON 文件";
    return { file, digest, pack: selectedPack, config: missing ? null : config };
  },
};
async function test() {
  w.eval(fs.readFileSync("dist/studio.js", "utf8"));
  await until(() => button("系统发现"), "navigation");
  await click("系统发现");
  await click("业务工具包");
  assert(button("读取工具包").disabled);
  assert.deepEqual(calls, []);
  await click("选择工具包");
  await until(() => button("复制 MCP 配置"), "loaded preview");
  const panel = q(".sp-business");
  assert.equal(q(".sp-business input").value, file);
  for (const t of [pack.title, pack.version, pack.origin, "未测试连接", digest, pack.spec_sha256,
    "lookup", "不发送认证", "无入参", "change", "需要认证", "可能写入", "记录编号",
    "AGENTOS_BUSINESS_TOKEN", "SSH 隧道", "手动合并", "结果未知", "_execute=true"]) assert(panel.textContent.includes(t), t);
  assert.equal(panel.querySelectorAll(".sp-op").length, 2);
  assert.equal(panel.querySelector("img"), null);
  const rows = [...panel.querySelectorAll("tbody tr")].map(row => row.textContent);
  assert.deepEqual(rows, ["path_idinteger记录编号是", "_executeboolean确认写入否", "_operationstring业务操作号是"]);
  assert.equal(copied, "");
  await click("复制 MCP 配置");
  assert.deepEqual(JSON.parse(copied), config);
  assert.deepEqual(calls, ["choose_business_pack", "preview_business_pack"]);
  selected = null;
  await click("选择工具包");
  assert.equal(calls.at(-1), "choose_business_pack");
  assert.equal(q(".sp-business input").value, file);
  await edit("bad");
  assert.equal(panel.querySelector("pre"), null);
  await click("读取工具包");
  assert.match(panel.querySelector("[role=alert]").textContent, /本机磁盘/);
  assert(!button("复制 MCP 配置"));
  await edit("  " + file + "  ");
  missing = true;
  await click("读取工具包");
  assert.match(panel.querySelector("[role=alert]").textContent, /校验失败/);
  assert(panel.textContent.includes("lookup"));
  assert(!button("复制 MCP 配置"));
  missing = false;
  await click("读取工具包");
  assert(button("复制 MCP 配置"));
  await click("清空路径");
  assert(!button("复制 MCP 配置") && !panel.querySelector("pre"));
  assert.equal(q(".sp-business input").value, "");
  assert.equal(w.localStorage.length + w.sessionStorage.length, 0);
  assert.deepEqual(calls, ["choose_business_pack", "preview_business_pack", "choose_business_pack",
    "preview_business_pack", "preview_business_pack", "preview_business_pack"]);
  const label = name => q('[aria-label="' + name + '"]');
  async function type(name, value) {
    const el = label(name);
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value").set.call(el, value);
    el.dispatchEvent(new w.Event("input", { bubbles: true }));
    await wait();
  }
  await click("接口清单");
  q(".sp-paste summary").click();
  await type("OpenAPI JSON 文本", "{}");
  await click("解析文本");
  await click("生成业务工具包");
  assert(button("另存为并预览").disabled);
  assert(label("选择 delete").disabled);
  await type("本机服务端口", "12345");
  await type("路径前缀", "/api");
  label("选择 lookup").click();
  await wait();
  assert(label("lookup query_tags").disabled);
  label("lookup query_count").click();
  await wait();
  await type("工具名 lookup", "items.list");
  label("选择 change").click();
  await wait();
  assert(label("change path_id").checked && label("change path_id").disabled);
  label("change body_text").click();
  await wait();
  await type("筛选可选操作", "lookup");
  assert(!label("选择 change"));
  await click("另存为并预览");
  assert.deepEqual(generatedRequest, {
    digest: pack.spec_sha256, origin: pack.origin, prefix: "/api",
    selection: [
      { id: "lookup", name: "items.list", auth: false, fields: ["query_count"] },
      { id: "change", name: "change", auth: true, fields: ["body_text"] },
    ],
  });
  assert(button("另存为并预览"));
  save = "failed";
  await click("另存为并预览");
  assert.match(q(".sp-builder [role=alert]").textContent, /不会被覆盖/);
  save = "ok";
  await click("另存为并预览");
  await until(() => button("复制 MCP 配置"), "automatic preview after creation");
  assert.equal(q(".sp-business input").value, file);
  assert.match(panel.textContent, /读回的工具包摘要/);
  assert.deepEqual(calls.slice(6), ["discover_api", "generate_business_pack", "generate_business_pack", "generate_business_pack"]);
  const before = calls.length;
  selectedPack = observed;
  await click("读取工具包");
  for (const t of [observed.title, observed.version, observed.origin, "只读预览", "未测试连接",
    "页面观察生成", "无需接口文档", "不自动录制页面", "3 个登录步骤", "1 个可能写入",
    "观察证据", "未核验原件", observed.evidence_sha256, digest, "_execute=true", "结果未知",
    "Node.js 22", "Chrome 或 Edge", "隔离试验账号", "AGENTOS_WEB_USER", "AGENTOS_WEB_PASSWORD"]) {
    assert(panel.textContent.includes(t), t);
  }
  assert.doesNotMatch(panel.textContent, /AGENTOS_BUSINESS_TOKEN|接口描述（包内声明）|合成服务|PATCH|GET/);
  assert.equal(panel.querySelector("img"), null);
  const summaries = [...panel.querySelectorAll(".sp-op summary")].map(s => s.textContent);
  assert.equal(summaries.length, 2);
  assert.match(summaries[0], /2 步.*record\.read.*页面控件.*0 个入参.*读取/);
  assert.match(summaries[1], /4 步.*record\.add.*页面控件.*3 个入参.*可能写入/);
  assert.deepEqual([...panel.querySelectorAll("tbody tr")].map(row => row.textContent),
    ["titlestring标题是", "_operationstring业务操作号是", "_executeboolean确认写入否"]);
  copied = "";
  await click("复制 MCP 配置");
  assert.deepEqual(JSON.parse(copied), config);
  assert.doesNotMatch(copied, /AGENTOS_|credential|login|steps/);
  missing = true;
  await click("读取工具包");
  assert(!button("复制 MCP 配置"));
  assert.match(panel.querySelector("[role=alert]").textContent, /校验失败/);
  assert.match(panel.textContent, /AGENTOS_WEB_PASSWORD/);
  missing = false;
  selectedPack = pack;
  await click("读取工具包");
  assert.match(panel.textContent, /AGENTOS_BUSINESS_TOKEN/);
  assert.doesNotMatch(panel.textContent, /AGENTOS_WEB_|record\.add|观察证据|登录步骤/);
  assert.deepEqual(calls.slice(before), Array(3).fill("preview_business_pack"));
  assert.equal(w.localStorage.length + w.sessionStorage.length, 0);
  await click("发现与核验");
  selected = file;
  await click("选择记录");
  await until(()=>button("复制核验 MCP 配置"),"evidence preview");
  assert(q(".sp-evidence").textContent.includes("对账找回"));
  assert(q(".sp-evidence").textContent.includes("原始回执 UNKNOWN"));
  await click("复制核验 MCP 配置");
  assert(JSON.parse(copied).mcpServers["agentos-review"]);
  console.log("evidence panel passed (simulated IPC)");
  console.log("observed pack UI passed (simulated IPC): source, login, evidence, read/write, parameters, steps, fixed config copy, missing component, switching back");
  console.log("pack generation UI passed (simulated IPC): selection, required/optional fields, unsupported methods, aliases, filter, save cancel/error/success, automatic preview");
  console.log("business pack UI passed (simulated IPC): picker/cancel, manual input, scope, arguments, local pinned config copy, missing component, reset");
}
test().catch(error => { console.error(error); process.exitCode = 1; }).finally(() => w.close());
