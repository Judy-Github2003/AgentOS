import React, { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { components } from "./library";

const pages = [
  "概览",
  "运行时",
  "MCP 连接",
  "工具目录",
  "工具试用",
  "Gateway",
  "AI Host",
  "ACP",
  "任务与事件",
  "审计",
  "组件库",
  "设置",
];
const hostNames = {
  codex: "Codex",
  deepseek: "DeepSeek Harness",
  claude: "Claude Code",
};
type Json = Record<string, any>;

function App() {
  const [page, select] = useState("概览");
  const [pending, setPending] = useState("");
  const [result, setResult] = useState<any>(null);
  const [error, setError] = useState("");
  const [health, setHealth] = useState<Json | null>(null);
  const [directory, setDirectory] = useState("");
  const [acpDirectory, setAcpDirectory] = useState("");
  const [acpId, setAcpId] = useState("odoo-purchase");
  const [transport, setTransport] = useState("http");
  const [server, setServer] = useState("");
  const [url, setUrl] = useState("");
  const [exports, setExports] = useState("");
  const [name, setName] = useState("runtime.health");
  const [input, setInput] = useState("{}");
  const [tools, setTools] = useState<Json[]>([]);
  const [host, setHost] = useState("codex");
  const [search, setSearch] = useState("");
  const [component, setComponent] = useState(components[0]);
  const [task, setTask] = useState("");
  const [taskRows, setTaskRows] = useState<Json[]>([]);

  async function run(action: string, arg?: string | Json) {
    setPending(action);
    setError("");
    try {
      const raw = await invoke<string>("control", {
        action,
        bundle:
          typeof arg === "string" ? arg : arg ? JSON.stringify(arg) : null,
      });
      const data = JSON.parse(raw);
      setResult(data);
      if (
        typeof arg === "object" &&
        arg.tool === "task.list" &&
        Array.isArray(data.structuredContent?.result)
      ) {
        setTaskRows(data.structuredContent.result);
      }
      if ((action === "health" || action === "start") && data.ok)
        setHealth(data.result);
      if (action.startsWith("client-") && Array.isArray(data.tools))
        setTools(data.tools);
      if (action === "stop") setHealth(null);
    } catch (e) {
      setError(String(e));
      setResult(null);
    } finally {
      setPending("");
    }
  }
  useEffect(() => {
    void run("status");
  }, []);
  const browse = () => run("client-" + transport, { action: "list", server });
  const call = (tool: string, args: Json = {}) =>
    run("client-" + transport, {
      action: "call",
      tool,
      arguments: args,
      server,
    });
  const act = (
    id: string,
    title: string,
    arg?: string | Json,
    confirm?: string,
  ) => (
    <button
      key={title}
      className="action"
      disabled={!!pending}
      onClick={() => {
        if (!confirm || window.confirm(confirm)) void run(id, arg);
      }}
    >
      {title}
    </button>
  );
  const primary = (title: string, fn: () => void) => (
    <button className="primary" disabled={!!pending} onClick={fn}>
      {title}
    </button>
  );
  function playground() {
    try {
      const args = JSON.parse(input);
      if (!args || Array.isArray(args) || typeof args !== "object")
        throw Error("参数必须是 JSON 对象");
      if (
        ["task.start", "task.cancel", "operation.reconcile"].includes(name) &&
        !window.confirm("对试点 ERP 任务执行 " + name + "？")
      )
        return;
      void call(name, args);
    } catch (e) {
      setError(String(e));
    }
  }

  const selectedTool = tools.find((t) => t.name === name);
  const body: Record<string, React.ReactNode> = {
    概览: (
      <section>
        <h2>Debian Core</h2>
        <dl>
          <div>
            <dt>实例</dt>
            <dd>AgentOS-Debian-Pilot</dd>
          </div>
          <div>
            <dt>运行时版本</dt>
            <dd>{health?.version ?? "待检查"}</dd>
          </div>
          <div>
            <dt>SQLite</dt>
            <dd>{health?.journal ?? "待检查"}</dd>
          </div>
        </dl>
        <div className="buttons">
          {act("health", "检查运行时")}
          {act("gateway-start", "启动并连接 Gateway")}
        </div>
      </section>
    ),
    运行时: (
      <>
        <section>
          <h2>WSL 2</h2>
          <div className="buttons">
            {act("status", "读取状态")}
            {act("start", "启动")}
            {act(
              "stop",
              "停止",
              undefined,
              "停止 AgentOS-Debian-Pilot？正在运行的任务会进入待核验状态。",
            )}
            {act("backup", "导出备份")}
            {act("providers", "检测平台")}
          </div>
        </section>
        <section>
          <h2>安装和版本管理</h2>
          <label htmlFor="bundle">签名包目录</label>
          <input
            id="bundle"
            value={directory}
            onChange={(e) => setDirectory(e.target.value)}
            placeholder="输入含 manifest.json 的包目录"
          />
          <div className="buttons">
            {act("verify", "校验", directory)}
            {act(
              "install",
              "导入 Core",
              directory,
              "导入专用 AgentOS-Debian-Pilot 实例？",
            )}
            {act("update", "升级", directory, "切换 Core 版本？")}
            {act("rollback", "回滚", undefined, "恢复上一版本？")}
          </div>
        </section>
      </>
    ),
    "MCP 连接": (
      <section>
        <label htmlFor="transport">传输方式</label>
        <select
          id="transport"
          value={transport}
          onChange={(e) => setTransport(e.target.value)}
        >
          <option value="http">Streamable HTTP · 127.0.0.1:8765/mcp</option>
          <option value="stdio">stdio · Debian Core</option>
          <option value="external">已登记上游 · HTTP</option>
        </select>
        <div className="buttons">
          {primary("连接并读取能力", browse)}
          {act("gateway-start", "启动 Gateway")}
          {act("connections", "已登记连接")}
        </div>
        <details open={transport === "external"}>
          <summary>管理上游连接</summary>
          <label htmlFor="server">连接名称</label>
          <input
            id="server"
            value={server}
            onChange={(e) => setServer(e.target.value)}
            placeholder="例如 knowledge"
          />
          <label htmlFor="url">MCP 地址</label>
          <input
            id="url"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="https://example.org/mcp"
          />
          <label htmlFor="exports">
            Gateway 允许名单（逗号分隔，留空仅本机使用）
          </label>
          <input
            id="exports"
            value={exports}
            onChange={(e) => setExports(e.target.value)}
          />
          <div className="buttons">
            {act(
              "connection-save",
              "保存连接",
              {
                id: server,
                url,
                exports: exports
                  .split(",")
                  .map((x) => x.trim())
                  .filter(Boolean),
              },
              "确认连接该地址，并向 Gateway 授权所填写的工具？",
            )}
            {act(
              "connection-remove",
              "移除连接",
              server,
              "从连接目录移除该地址及 Gateway 工具？",
            )}
          </div>
        </details>
      </section>
    ),
    工具目录: (
      <section>
        {primary("刷新工具列表", browse)}
        <ul className="items">
          {tools.map((t) => (
            <li key={t.name}>
              <button
                className="action"
                onClick={() => {
                  setName(t.name);
                  setInput("{}");
                  select("工具试用");
                }}
              >
                {t.name}
              </button>
              <span>{t.description}</span>
            </li>
          ))}
        </ul>
      </section>
    ),
    工具试用: (
      <section>
        <label htmlFor="toolName">工具名</label>
        <input
          id="toolName"
          value={name}
          onChange={(e) => setName(e.target.value)}
          list="tool-names"
        />
        <datalist id="tool-names">
          {tools.map((t) => (
            <option key={t.name} value={t.name} />
          ))}
        </datalist>
        <label htmlFor="arguments">JSON 参数</label>
        <textarea
          id="arguments"
          rows={5}
          value={input}
          onChange={(e) => setInput(e.target.value)}
        />
        {selectedTool && (
          <details>
            <summary>输入结构和注解</summary>
            <pre>
              {JSON.stringify(
                {
                  schema: selectedTool.inputSchema,
                  annotations: selectedTool.annotations,
                },
                null,
                2,
              )}
            </pre>
          </details>
        )}
        <div className="buttons">{primary("调用工具", playground)}</div>
      </section>
    ),
    Gateway: (
      <section>
        <h2>127.0.0.1:8765/mcp</h2>
        <label htmlFor="identity">权限主体</label>
        <select
          id="identity"
          value={host}
          onChange={(e) => setHost(e.target.value)}
        >
          {Object.entries({ ...hostNames, studio: "Studio" }).map(([k, v]) => (
            <option key={k} value={k}>
              {v}
            </option>
          ))}
        </select>
        <div className="buttons">
          {act("gateway-start", "启动")}
          {act("policy", "读取策略")}
          {act(
            "permission",
            "允许采购工作流",
            { host, mode: "enable" },
            "允许该 Host 在已启用的合成 ERP 试点提交采购任务？",
          )}
          {act("permission", "撤销写权限", { host, mode: "disable" })}
        </div>
      </section>
    ),
    "AI Host": (
      <section>
        <label htmlFor="host">目标客户端</label>
        <select
          id="host"
          value={host}
          onChange={(e) => setHost(e.target.value)}
        >
          {Object.entries(hostNames).map(([k, v]) => (
            <option key={k} value={k}>
              {v}
            </option>
          ))}
        </select>
        <div className="buttons">
          {act("profile", "预览配置差异", { host, mode: "preview" })}
          {act(
            "profile",
            "写入试点配置",
            { host, mode: "apply" },
            "将配置写入独立 AgentOS 试点配置目录？",
          )}
          {act("profile", "回滚配置", { host, mode: "rollback" })}
        </div>
      </section>
    ),
    ACP: (
      <section>
        <h2>能力包管理</h2>
        <label htmlFor="acpDirectory">签名 ACP 包目录</label>
        <input
          id="acpDirectory"
          value={acpDirectory}
          onChange={(e) => setAcpDirectory(e.target.value)}
        />
        <label htmlFor="acpId">目标能力包</label>
        <select
          id="acpId"
          value={acpId}
          onChange={(e) => setAcpId(e.target.value)}
        >
          <option value="odoo-purchase">Odoo 采购</option>
          <option value="dolibarr-purchase">Dolibarr 采购</option>
        </select>
        <div className="buttons">
          {primary("读取 ACP 能力目录", () => {
            void call("acp.list");
          })}
          {act(
            "acp-install",
            "校验并导入",
            acpDirectory,
            "安装或更新签名能力包？",
          )}
          {act(
            "acp-toggle",
            "启用",
            { id: acpId, mode: "enable" },
            "允许试点任务使用此能力包？",
          )}
          {act("acp-toggle", "禁用", { id: acpId, mode: "disable" })}
          {act(
            "acp-rollback",
            "回滚配置",
            undefined,
            "恢复前一次 ACP 目录设置？",
          )}
        </div>
      </section>
    ),
    任务与事件: (
      <>
        <section>
          <div className="buttons">
            {primary("刷新任务", () => {
              void call("task.list");
            })}
          </div>
          <label htmlFor="task">任务 ID</label>
          <input
            id="task"
            value={task}
            onChange={(e) => setTask(e.target.value)}
          />
          <div className="buttons">
            {["task.status", "task.events", "task.result"].map((t) => (
              <button
                className="action"
                key={t}
                disabled={!!pending || !task}
                onClick={() => void call(t, { task_id: task })}
              >
                {t}
              </button>
            ))}
          </div>
        </section>
        {taskRows.length > 0 && (
          <section>
            <h2>最近任务</h2>
            <div className="table-scroll">
              <table className="task-list">
                <thead>
                  <tr>
                    <th>任务</th>
                    <th>来源</th>
                    <th>状态</th>
                    <th>订单</th>
                  </tr>
                </thead>
                <tbody>
                  {taskRows.map((row) => (
                    <tr
                      key={row.task_id}
                      data-actor={row.actor}
                      data-state={row.state}
                    >
                      <td>
                        <button
                          className="task-link"
                          onClick={() => setTask(row.task_id)}
                        >
                          {row.task_id}
                        </button>
                      </td>
                      <td>
                        {hostNames[row.actor as keyof typeof hostNames] ??
                          row.actor}
                      </td>
                      <td>
                        <span className="task-state">{row.state}</span>
                      </td>
                      <td>
                        {row.output?.order?.name ??
                          row.output?.order?.ref ??
                          "—"}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </section>
        )}
      </>
    ),
    审计: (
      <section>
        <h2>Gateway 调用记录</h2>
        <div className="buttons">{act("audit", "读取最近 100 条")}</div>
      </section>
    ),
    组件库: (
      <section>
        <label htmlFor="search">搜索组件</label>
        <input
          id="search"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          placeholder="名称、环境或用途"
        />
        <ul className="items">
          {components
            .filter((c) =>
              c.join(" ").toLowerCase().includes(search.toLowerCase()),
            )
            .map((c) => (
              <li key={c[0]}>
                <button className="action" onClick={() => setComponent(c)}>
                  {c[0]}
                </button>
              </li>
            ))}
        </ul>
        <h2>{component[0]}</h2>
        <p>{component[1]}</p>
        <pre>{component[2]}</pre>
        <p>{component[3]}</p>
      </section>
    ),
    设置: (
      <section>
        <h2>本机试点</h2>
        <div className="buttons">
          {act("preflight", "检查本机")}
          {act("providers", "检查 Provider")}
        </div>
      </section>
    ),
  };

  return (
    <main>
      <aside>
        <div className="brand">
          <i />
          AgentOS Studio
        </div>
        <nav aria-label="工作区">
          {pages.map((n) => (
            <button
              key={n}
              className={page === n ? "selected" : ""}
              onClick={() => {
                select(n);
                setError("");
                setResult(null);
              }}
            >
              {n}
            </button>
          ))}
        </nav>
        <footer>0.2.0 · 客户试点</footer>
      </aside>
      <article>
        <header>
          <h1>{page}</h1>
        </header>
        {body[page]}
        {page !== "组件库" && (
          <section className="result" aria-live="polite">
            <h2>操作结果</h2>
            {error ? (
              <pre className="err">{error}</pre>
            ) : page === "任务与事件" &&
              Array.isArray(result?.structuredContent?.result) &&
              result.structuredContent.result[0]?.task_id &&
              !pending ? (
              <details>
                <summary>查看任务原始 JSON</summary>
                <pre>
                  {JSON.stringify(result.structuredContent.result, null, 2)}
                </pre>
              </details>
            ) : (
              <pre>
                {pending
                  ? "正在执行…"
                  : result
                    ? JSON.stringify(result, null, 2)
                    : "等待操作"}
              </pre>
            )}
          </section>
        )}
      </article>
    </main>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
