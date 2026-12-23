// UI-only tests. Use the jsdom installation documented in tool-center.cjs.
// No network requests or real Tauri commands. Not included in the Studio build.
const fs = require("node:fs"),
  assert = require("node:assert/strict");
function simulate(w) {
  w.calls = [];
  w.fail = false;
  w.gh = true;
  w.__TAURI_INTERNALS__ = {
    invoke: async (command, args) => {
      if (command === "control") return JSON.stringify({});
      w.calls.push([command, args]);
      if (w.fail) throw "连接已断开";
      if (command === "discover_api")
        return {
          title: "库存服务 · 合成测试",
          version: "1.0",
          format: "OpenAPI 3.0.3",
          warnings: [],
          operations: [
            {
              method: "GET",
              id: "list",
              path: "/inventory",
              summary: "查询库存记录",
              risk: "read",
              description: "",
              auth: ["Bearer"],
              responseCodes: ["200", "401"],
              params: [
                {
                  name: "limit",
                  location: "query",
                  kind: "integer",
                  required: false,
                },
              ],
            },
            {
              method: "POST",
              id: "add",
              path: "/inventory",
              summary: "新增库存记录",
              risk: "write",
              description: "",
              auth: ["Bearer"],
              params: [],
            },
          ],
        };
      if (command === "lab_center")
        return {
          items: [
            {
              id: "fixture",
              name: "隔离测试工具",
              purpose: "模拟 MCP 工具",
              path: "C:\\Test\\mcp.exe",
              args: ["serve"],
              tools: ["read"],
              installed: true,
            },
          ],
          verified: args.action === "test",
          message: args.action === "trial" ? "UNKNOWN" : "已返回",
          detail: "模拟回执",
        };
      if (command === "studio_update")
        return {
          current: "0.2.9",
          latest: "0.3.0",
          available: true,
          previous: "0.2.8",
          installed: "0.2.9",
          dir: "C:\\Test\\Studio",
          gh: w.gh,
          message:
            args.action === "check" ? "发现新版本" : "本机版本信息已读取。",
          sha256: null,
        };
      throw "Unexpected command";
    },
  };
}
module.exports = simulate;
async function main() {
  const { JSDOM } = require("../node_modules/.tc-check/node_modules/jsdom");
  const dom = new JSDOM(fs.readFileSync("dist/index.html", "utf8"), {
    url: "http://tauri.localhost",
    runScripts: "outside-only",
    pretendToBeVisual: true,
  });
  const w = dom.window,
    d = w.document;
  try {
    w.scrollTo = () => {};
    w.HTMLDialogElement.prototype.showModal = function () {
      this.open = true;
    };
    simulate(w);
    // Give React's scheduled render and any resulting effects distinct turns.
    async function settle() {
      for (let i = 0; i < 4; i++)
        await new Promise((resolve) => setTimeout(resolve, 15));
    }
    const q = (s) => d.querySelector(s);
    const byLabel = (t) => q('[aria-label="' + t + '"]');
    const btn = (t) =>
      [...d.querySelectorAll("button")].find(
        (e) => e.textContent === t && !e.closest("[hidden]"),
      );
    async function click(t) {
      const e = btn(t);
      assert(e, "missing " + t);
      assert(!e.disabled, "disabled " + t);
      e.click();
      await settle();
    }
    async function type(t, v) {
      const el = byLabel(t);
      Object.getOwnPropertyDescriptor(
        Object.getPrototypeOf(el),
        "value",
      ).set.call(el, v);
      el.dispatchEvent(new w.Event("input", { bubbles: true }));
      await settle();
    }
    w.eval(fs.readFileSync("dist/studio.js", "utf8"));
    await settle();
    assert.equal(w.calls.length, 0);
    await click("系统发现");
    for (const url of [
      "http://example.org",
      "https://abc@example.org",
      "https://example.org/?a=b",
      "https://example.org/#a",
    ]) {
      await type("公开描述地址", url);
      await click("读取地址");
      assert(q(".discovery [role=alert]"));
    }
    assert.equal(w.calls.length, 0);
    const url = "https://example.org/spec.json";
    await type("公开描述地址", url);
    await click("读取地址");
    assert.equal(w.calls[0][1].input, url);
    assert.equal(d.querySelectorAll(".sp-op").length, 2);
    await type("搜索操作", "limit");
    assert.equal(d.querySelectorAll(".sp-op").length, 1);
    assert.match(q(".sp-op").textContent, /Bearer/);
    assert.match(q(".sp-op").textContent, /200、401/);
    await click("复制清单");
    assert.match(q(".sp-manual textarea").value, /inventory/);
    const file = q(".discovery input[type=file]");
    async function choose(size, body) {
      Object.defineProperty(file, "files", {
        value: [{ size, text: async () => body }],
        configurable: true,
      });
      file.dispatchEvent(new w.Event("change", { bubbles: true }));
      await settle();
    }
    await choose(2200000, "{}");
    assert.match(q(".discovery [role=alert]").textContent, /2 MiB/);
    await choose(10, url);
    assert.equal(w.calls.length, 1);
    await choose(10, "{}");
    assert.equal(w.calls[1][1].input, "{}");
    assert.equal(q(".sp-paste").open, false);
    q(".sp-paste summary").click();
    await type("OpenAPI JSON 文本", url);
    await click("解析文本");
    assert.equal(w.calls.length, 2);
    await click("清空");
    assert(btn("解析文本").disabled);
    await type("OpenAPI JSON 文本", "{}");
    await click("解析文本");
    assert.equal(w.calls[2][1].input, "{}");
    assert.equal(q(".sp-paste").open, false);
    assert.equal(byLabel("OpenAPI JSON 文本").value, "");
    await click("MCP 工具");
    assert.equal(w.calls.at(-1)[1].action, "status");
    await click("测试连接");
    assert.equal(w.calls.at(-1)[1].id, "fixture");
    assert.match(q(".discovery").textContent, /MCP 连接已核验/);
    w.fail = true;
    await click("测试连接");
    assert.match(q(".discovery [role=alert]").textContent, /连接已断开/);
    assert.doesNotMatch(q(".discovery").textContent, /MCP 连接已核验/);
    w.fail = false;
    await click("运行核验");
    await click("取消");
    assert.equal(w.calls.at(-1)[1].action, "test");
    await click("运行核验");
    await click("确认运行");
    assert.equal(w.calls.at(-1)[1].action, "trial");
    assert.match(q(".discovery [role=alert]").textContent, /UNKNOWN/);
    w.gh = false;
    await click("版本更新");
    assert(btn("检查更新").disabled);
    assert.equal(w.calls.at(-1)[1].action, "status");
    w.gh = true;
    await click("刷新本机状态");
    assert(btn("下载校验并启动").disabled);
    await click("检查更新");
    await click("下载校验并启动");
    await click("取消");
    assert.equal(w.calls.at(-1)[1].action, "check");
    await click("下载校验并启动");
    await click("确认安装");
    assert.equal(w.calls.at(-1)[1].action, "install");
    assert(btn("下载校验并启动").disabled);
    await click("打开目录");
    assert.equal(w.calls.at(-1)[1].action, "open");
    await click("启动上一版");
    await click("确认启动");
    assert.equal(w.calls.at(-1)[1].action, "rollback");
    await click("检查更新");
    w.fail = true;
    await click("检查更新");
    assert.match(q(".releases [role=alert]").textContent, /连接已断开/);
    assert(btn("下载校验并启动").disabled);
    console.log(
      JSON.stringify({
        scope: "UI only, simulated Tauri IPC",
        result: "PASS",
        actions: w.calls.map(([k, args]) => args.action || k),
      }),
    );
  } finally {
    w.close();
  }
}
if (require.main === module)
  main().catch((e) => {
    console.error(e);
    process.exitCode = 1;
  });
