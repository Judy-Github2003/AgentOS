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
  ["<script>bad()</script>", "guide", null], ["Disabled", "toggle", true], ["Mixed", "toggle", null], ["Field", "fill", null], ...Array.from({length:9},(_,n)=>["Limit"+n,"toggle",false]),
].map(([label,action,value], i) => ({
  label, action, value, ref: i.toString(16).padStart(64,"0"), enabled: label !== "Disabled",
  ambiguous: label === "Twin", role: action === "toggle" ? "复选框" : "按钮",
}));
const studioPath = "C:\\Test\\AgentOS-Studio.exe";
let session = null, sequence = 0, copied, failure, truncated = false, next = "verified", finish;
const calls = [], writes = [], recipes = [], pauses = [];
let progress={active:false,stage:'idle'}, stale=false;
function plan(steps){
  return {ready:true,effect:steps.some(s=>s.expect) ? "invoke" : "controls",steps:steps.map(s=>{
    const c=controls.find(c=>c.ref===s.ref);assert(c);
    return {label:c.label,role:c.role,action:c.action,desired:s.desired,skip:"desired" in s && c.value===s.desired,textLength:s.text?.length};
  })};
}
const userCalls=()=>calls.filter(c=>!["recipes","progress"].includes(c));
w.scrollTo = () => {};
Object.defineProperty(w.navigator, "clipboard", { value: { writeText: async value => { copied = value; } } });
const liveCalls = [];
let liveReady = false;
w.__TAURI_INTERNALS__ = {
  invoke: async (cmd, payload) => {
    if (cmd === "control") return JSON.stringify({});
    if (cmd === "live_center") {
      const {action} = payload;
      if (action !== "status") liveCalls.push(action);
      if (action === "settings" || action === "panel") liveReady = true;
      if (action === "exit") liveReady = false;
      return {ready:liveReady, provider:"本机快捷指令", mode:"只指引", key:"Ctrl+Shift+Space"};
    }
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
      case "progress": return {...progress};
      case "preview": return plan(args.steps);
      case "recipes": return {items:recipes.map(({id,name,count})=>({id,name,count}))};
      case "save": {
        const row={id:"r"+recipes.length,name:args.name,count:args.steps.length};
        recipes.push({...row,steps:JSON.parse(JSON.stringify(args.steps))});return row;
      }
      case "resolve": {
        if(stale) throw "stale_recipe";
        const r=recipes.find(r=>r.id===args.id);assert(r);
        return {steps:r.steps,preview:plan(r.steps)};
      }
      case "forget": {
        const i=recipes.findIndex(r=>r.id===args.id);assert(i>=0);recipes.splice(i,1);
        return {removed:true};
      }
      case "pause": case "resume": {
        assert(progress.active);assert.equal(progress.operation,args.operation);
        pauses.push(action);progress.stage=action==="pause"?"paused":"running";return {requested:true};
      }
      case "observe": return { ...session, visited: 23, truncated, controls: controls.map(c => ({...c})) };
      case "guide": assert.equal(args.ref, controls[0].ref); return { status: "shown", changed: false };
      case "compare": return { version: "1.4.1", controls: 7, roles: { button: 7 }, complete: false };
      case "run": {
        assert(args.steps.length > 0 && args.steps.length<=8);
        assert.match(args.operation, /^[a-f0-9-]{36}$/);
        assert(!writes.some(w => w.operation === args.operation));
        writes.push(JSON.parse(JSON.stringify(args)));
        if (next === "pending") { progress={active:true,stage:"checking",operation:args.operation,index:1,total:args.steps.length}; return new Promise(resolve => { finish = resolve; }); }
        for (const step of args.steps) {
        if (next === "verified" && Object.hasOwn(step,"desired")) {
          controls.find(c => c.ref === step.ref).value = step.desired;
        }
        }
        return { status: next, steps: args.steps.map(()=>({ dispatched: true, outcome: next === "verified" ? "control_verified" : "UNKNOWN" })) };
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
  await click("打开指令栏");
  assert(q(".live36").textContent.includes("Ctrl+Shift+Space"));
  await click("模型设置");
  await click("显示指令栏");
  await click("停止任务");
  await click(q('[aria-label="退出实时助手"]'));
  assert(button("打开指令栏"));
  assert.deepEqual(liveCalls, ["panel", "settings", "panel", "stop", "exit"]);
  assert(button("连接窗口").disabled);
  assert(!q(".da-permission input").checked);
  await input(".da-pick select", windows[0].key);
  await click(q(".da-permission input"));
  assert(q(".da-permission input").checked);
  await input(".da-pick select", windows[1].key);
  assert(!q(".da-permission input").checked);
  await click("连接窗口");
  assert.equal(session.allowActions, false);
  assert.deepEqual(userCalls().slice(-2), ["bind","observe"]);
  assert.match(page(), /AI 仅可查看/);
  assert(!q(".desktop-page script"));
  assert(row("Twin").disabled);
  await click("复制自动连接配置");
  assert.deepEqual(JSON.parse(copied), {
    mcpServers: { "agentos-desktop": { command: studioPath, args: ["--desktop-agent-mcp"] } },
  });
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
  assert.deepEqual(userCalls().slice(-2), ["status","observe"]);
  assert.match(page(), /已允许 AI 操作/);
  next = "verified";
  // Build, reorder and edit a mixed flow. Explicit preview precedes execution.
  await click(row("Folder"));
  await click("加入流程");
  await click(row("Field"));
  await input('.da-execute input',"Field-1");
  await click("加入流程");
  assert.equal(d.querySelectorAll(".da-steps li").length,2);
  assert.match(page(),/流程与填写内容仅保存在本机/);
  assert(!button("执行流程"));
  await click(q('[aria-label="上移第2步"]'));
  assert.match(q(".da-steps li").textContent,/Field/);
  await click("预览流程");
  assert(button("执行流程"));
  await input('[aria-label="第1步填写内容"]',"Field-2");
  assert(!button("执行流程"));
  await click("预览流程");
  await input('[aria-label="流程名称"]',"记录流程");
  await click("保存到本机");
  assert.equal(recipes[0].steps[0].text,"Field-2");
  await click("清空步骤");
  await input('.da-save select',"r0");
  stale=true;await click("载入预览");
  assert.match(page(),/不匹配/);assert(!button("执行流程"));
  stale=false;await click("载入预览");
  assert.equal(q('[aria-label="第1步填写内容"]').value,"Field-2");
  assert.equal(writes.length,4);
  await input('[aria-label="第1步填写内容"]',"Field-3");
  await click("预览流程");await click("执行流程");
  assert.deepEqual(writes.at(-1).steps, [{ref:controls[9].ref,text:"Field-3"},{ref:controls[1].ref,desired:true}]);
  assert.match(page(),/已核验 2 步/);
  assert.equal(recipes[0].steps[0].text,"Field-2");
  await input('.da-save select',"r0");await click(q('[aria-label="删除本机流程"]'));await click("确认删除");
  assert.equal(recipes.length,0);
  await click(row("Folder"));await click("加入流程");await click(q('[aria-label="移除第1步"]'));
  assert(!q(".da-steps"));
  for (let i=0; i<8; i++) { await click(row("Limit"+i)); await click("加入流程"); }
  assert.equal(d.querySelectorAll(".da-steps li").length,8);
  await click(row("Limit8"));assert(button("已满 8 步").disabled);await click("清空步骤");
  next = "pending";
  await click(row("Option"));
  await click("取消勾选「Option」");
  assert(finish);
  for (let i=0;i<30&&!button("暂停");i++) await settle();
  assert.match(page(),/正在核对结果/);await click("暂停");assert.match(page(),/已暂停/);await click("继续");
  assert.deepEqual(pauses,["pause","resume"]);
  assert(button("刷新控件").disabled);
  await click("停止并断开");
  assert(!session);
  assert.match(page(), /已发出的操作可能生效/);
  finish({ status:"verified", steps:[{ outcome:"control_verified", dispatched:true }] });
  await settle();
  assert(!q(".da-items"));
  assert.doesNotMatch(page(), /控件变化已核验/);
  assert.equal(writes.length, 6);
  console.log(JSON.stringify({ scope: "UI only, simulated desktop IPC", result: "PASS", liveCalls, calls }));
}
test().catch(e => { console.error(e); process.exitCode=1; }).finally(() => w.close());
