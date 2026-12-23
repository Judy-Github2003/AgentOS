// Run after npm run build. Uses the isolated jsdom install documented in tool-center.cjs.
// UI fixture only. No network, filesystem credentials or real Tauri calls.
const assert = require("node:assert/strict");
const fs = require("node:fs");

function simulate(w, cached = false) {
  w.notionCalls = [];
  w.offline = false;
  w.stale = false;
  w.invalid = false;
  w.denied = false;
  let blocked = false;
  let configured = cached;
  let sync = cached ? 1 : 0;
  let enabled = false;
  w.scrollTo = () => {};
  w.__TAURI_INTERNALS__ = {
    invoke: async (command, args) => {
      if (command === "control") return JSON.stringify({});
      if (command !== "notion_center") throw "unexpected command";
      const { action, input } = args;
      if (!input) throw "missing input";
      // Store only the invocation shape for the connection action, never the credential.
      w.notionCalls.push([
        action,
        action === "connect"
          ? Object.keys(input)
          : JSON.parse(JSON.stringify(input)),
      ]);
      if (action === "connect") {
        if (w.invalid) throw "无效令牌 " + input.token;
        if (!input.token) throw "缺少令牌";
        configured = true;
        sync = 0;
        enabled = false;
      }
      if (action === "disconnect") {
        configured = false;
        sync = 0;
        enabled = false;
      }
      if (action === "test" || action === "sync") {
        if (w.denied) {
          blocked = true;
          enabled = false;
          throw "Notion 拒绝访问（403）";
        }
        if (w.offline) throw "网络不可用，请检查网络";
        if (!configured) throw "未配置";
      }
      if (action === "sync") {
        blocked = false;
        sync++;
        enabled = false;
      }
      if (action === "enable") enabled = input.enabled;
      let items = [
        {
          id: "local-1",
          name: "本地检查",
          description: "审阅检查步骤",
          version: "1",
          plugin: "工作流",
          source: "local",
          enabled: false,
        },
      ];
      if (sync)
        items.push({
          id: "remote-1",
          name: "整理评审记录",
          description: "提取记录中的关键讨论与后续任务。",
          version: String(sync),
          plugin: "协作",
          source: "notion",
          enabled,
        });
      const result = {
        configured,
        blocked,
        items,
        lastSync: sync ? "2026-12-21T05:01:01Z" : null,
        lastTest: configured ? "2026-12-21T05:01:00Z" : null,
        mcpInstalled: true,
        mcpPath: "C:\\Studio\\notion.exe",
        message: "操作完成",
      };
      if (action === "detail") {
        result.detail = {
          id: input.id,
          version: w.stale ? "invalid" : input.version,
          markdown:
            "# 评审步骤\n\n<img src=x onerror=alert(1)> \n[未执行](https://example.invalid)",
        };
      }
      return result;
    },
  };
}
module.exports = simulate;

async function run(cached) {
  const { JSDOM } = require("../node_modules/.tc-check/node_modules/jsdom");
  const dom = new JSDOM(fs.readFileSync("dist/index.html", "utf8"), {
    url: "http://tauri.localhost",
    runScripts: "outside-only",
    pretendToBeVisual: true,
  });
  const w = dom.window,
    d = w.document;
  try {
    simulate(w, cached);
    w.HTMLDialogElement.prototype.showModal = function () {
      this.open = true;
    };
    let copied = "",
      download = "";
    Object.defineProperty(w.navigator, "clipboard", {
      value: {
        writeText: async (text) => {
          copied = text;
        },
      },
    });
    w.URL.createObjectURL = () => "blob:offline";
    w.URL.revokeObjectURL = () => {};
    w.HTMLAnchorElement.prototype.click = function () {
      download = this.download;
    };
    const turns = async () => {
      for (let i = 0; i < 4; i++)
        await new Promise((resolve) => setTimeout(resolve, 10));
    };
    const q = (s) => d.querySelector(s);
    const text = () => q(".notion-page").textContent;
    const btn = (t) =>
      [...d.querySelectorAll("dialog[open] button, button")].find(
        (el) =>
          el.textContent.trim() === t &&
          !el.closest("[hidden]") &&
          (!q("dialog[open]") || el.closest("dialog[open]")),
      );
    async function click(target) {
      const el = typeof target === "string" ? btn(target) : target;
      assert(el, "missing button " + target);
      assert(!el.disabled, "disabled control " + target);
      el.click();
      await turns();
    }
    const input = async (type, v) => {
      const el = q('.notion-page input[type="' + type + '"]');
      Object.getOwnPropertyDescriptor(
        w.HTMLInputElement.prototype,
        "value",
      ).set.call(el, v);
      el.dispatchEvent(new w.Event("input", { bubbles: true }));
      await turns();
    };
    const last = () => w.notionCalls.at(-1);
    w.eval(fs.readFileSync("dist/studio.js", "utf8"));
    await turns();
    assert.equal(w.notionCalls.length, 0);
    await click("Notion 技能库");
    assert.deepEqual(last(), ["status", {}]);
    if (cached) {
      assert.match(text(), /仅本机缓存/);
      assert(!q(".nt-form"));
      w.offline = true;
      await click("测试连接");
      assert.match(text(), /连接失败/);
      assert.match(text(), /网络不可用/);
      await click(q(".nt-options button"));
      assert.match(text(), /连接失败/);
      assert(q(".nt-preview"));
      w.offline = false;
      await click("测试连接");
      assert.match(text(), /已连接/);
      assert.equal(q(".notion-page [role=alert]"), null);
      w.denied = true;
      await click("增量同步");
      assert.deepEqual(last(), ["status", {}]);
      assert.match(text(), /MCP 读取已暂停/);
      assert(!q(".nt-preview"));
      await click(q(".nt-options button"));
      assert(btn("允许 MCP 读取").disabled);
      w.denied = false;
      await click("测试连接");
      assert.match(text(), /MCP 读取已暂停/);
      await click("增量同步");
      assert.doesNotMatch(text(), /MCP 读取已暂停/);
      assert.match(text(), /未授权 MCP/);
      return;
    }
    const secret = "test-only-" + Date.now();
    assert(btn("保存并验证").disabled);
    await click("复制开发者门户链接");
    assert.equal(copied, "https://app.notion.com/developers/connections");
    await click("复制技能指南链接");
    assert.equal(
      copied,
      "https://www.notion.com/help/create-and-manage-skills",
    );
    await input("password", secret);
    await click("工具管理");
    assert(!q(".notion-page input[type=password]"));
    await click("Notion 技能库");
    assert.equal(q(".nt-token input").value, "");
    await click("内置技能");
    assert.equal(w.notionCalls.length, 1);
    assert(!q(".nt-preview"));
    await click(q(".nt-options button"));
    assert.deepEqual(last(), ["detail", { id: "local-1", version: "1" }]);
    assert(!btn("允许 MCP 读取"));
    const preview = q(".nt-preview pre");
    assert.match(preview.textContent, /<img/);
    assert(!q(".nt-preview img, .nt-preview a"));
    await click("复制正文");
    assert.equal(copied, preview.textContent);
    await click("导出 SKILL.md");
    assert.equal(download, "SKILL.md");
    await click("来自 Notion");
    w.invalid = true;
    await input("password", secret);
    await click("保存并验证");
    assert.equal(q(".nt-token input").value, "");
    assert(!d.body.innerHTML.includes(secret));
    assert.match(q(".notion-page [role=alert]").textContent, /已隐藏/);
    w.invalid = false;
    await input("password", secret);
    await click("保存并验证");
    assert.deepEqual(last(), ["connect", ["token"]]);
    assert(!q(".nt-form"));
    await click("测试连接");
    assert.deepEqual(last(), ["test", {}]);
    await click("增量同步");
    assert.deepEqual(last(), ["sync", {}]);
    await input("search", "无法匹配");
    assert(!q(".nt-options"));
    await input("search", "协作");
    assert.deepEqual(last(), ["sync", {}]);
    w.stale = true;
    await click(q(".nt-options button"));
    assert.match(text(), /版本已变化/);
    assert(!q(".nt-preview"));
    w.stale = false;
    await click(q(".nt-options button"));
    await click("允许 MCP 读取");
    await click("取消");
    assert.equal(last()[0], "detail");
    await click("允许 MCP 读取");
    await click("确认允许");
    assert.deepEqual(last(), [
      "enable",
      { id: "remote-1", version: "1", enabled: true },
    ]);
    await click("关闭 MCP 读取");
    assert.equal(last()[1].enabled, false);
    await click("允许 MCP 读取");
    await click("确认允许");
    await click("增量同步");
    assert(!q(".nt-preview"));
    assert.match(text(), /未授权 MCP/);
    await click(q(".nt-mcp summary"));
    await click("复制 MCP 配置");
    assert.deepEqual(JSON.parse(copied), {
      mcpServers: {
        "notion-skills": { command: "C:\\Studio\\notion.exe", args: [] },
      },
    });
    await click("复制 Codex 配置");
    assert.equal(copied, '[mcp_servers.notion-skills]\ncommand = "C:\\\\Studio\\\\notion.exe"\nargs = []');
    await click(q(".nt-mcp input[type=checkbox]"));
    await click("复制 MCP 配置");
    assert.deepEqual(JSON.parse(copied).mcpServers["notion-skills"].args, ["--manage"]);
    await click("复制 Codex 配置");
    assert.match(copied, /args = \["--manage"\]/);
    await click("更换连接");
    await input("password", secret);
    await click("保存并验证");
    await click("取消");
    assert.equal(last()[0], "sync");
    await click("保存并验证");
    await click("确认更换");
    assert.equal(last()[0], "connect");
    assert(!q(".nt-options"));
    await click("增量同步");
    await click("断开并清除缓存");
    await click("取消");
    assert.equal(last()[0], "sync");
    await click("断开并清除缓存");
    await click("确认断开");
    assert.deepEqual(last(), ["disconnect", {}]);
    assert(!q(".nt-options"));
    assert(!d.body.innerHTML.includes(secret));
    assert.equal(w.localStorage.length, 0);
    assert.equal(w.sessionStorage.length, 0);
    assert.equal(w.location.href, "http://tauri.localhost/");
  } finally {
    w.close();
  }
}
if (require.main === module)
  (async () => {
    await run(false);
    await run(true);
    console.log(
      JSON.stringify({
        scope: "UI only, simulated Tauri IPC",
        result: "PASS",
        bundleSha256: require("node:crypto")
          .createHash("sha256")
          .update(fs.readFileSync("dist/studio.js"))
          .digest("hex"),
        checks: [
          "auth field clearing",
          "secret omission",
          "cached/offline/online",
          "read-only plain text",
          "copy/export",
          "selection before access",
          "version mismatch",
          "sync clears prior authorization",
          "Codex TOML and MCP JSON configuration",
          "403 pause, status refresh and manual reauthorization",
          "replace and disconnect confirmation",
        ],
      }),
    );
  })().catch((e) => {
    console.error(e);
    process.exitCode = 1;
  });
