import { invoke } from "@tauri-apps/api/core";
import {
  ArrowRight, ChevronRight, FileText, Pencil, Play, Plug, RefreshCw,
  RotateCcw, Search, Square,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import "./tool-center.css";

type Tool = {
  id: string;
  name: string;
  category: string;
  purpose: string;
  environment: string;
  path: string;
  version: string;
  installed: string;
  running: string;
  connection: string;
  mcp: string;
  business: string;
  details: string[];
  advice: string;
  managed: boolean;
  owned: boolean;
  configurable: boolean;
};
type Report = { items: Tool[]; updated: string; logs: string[]; message: string };
const pendingText = {
  scan: "正在刷新工具状态",
  test: "正在测试连接",
  save: "正在保存路径",
  reset: "正在恢复默认路径",
  start: "正在启动",
  stop: "正在停止",
};
type Action = keyof typeof pendingText;
const stages = [
  ["installed", "安装"],
  ["running", "运行"],
  ["connection", "连接或调用"],
  ["mcp", "MCP 实调"],
  ["business", "业务实测"],
] as const;

function statusLabel(value: string) {
  if (/^pending$/i.test(value)) return "等待检查";
  if (!value || /^unknown$/i.test(value)) return "未知";
  return value;
}
function statusTone(value: string) {
  if (/^(已安装|运行中|可调用|已连接|已通过)$/.test(value)) return "ready";
  if (/部分|未知|未找到|不可用|拒绝|不足|失败|错误|断开|无权限|未连接|中断|未授权|error|unknown/i.test(value))
    return "attention";
  return "neutral";
}
function Status({ value }: { value: string }) {
  const text = statusLabel(value);
  return <span className="tc-status" data-tone={statusTone(text)}>{text}</span>;
}

function ToolInfo({
  tool, busy, stale, run, openEnvironment,
}: {
  tool: Tool;
  busy: Action | null;
  stale: boolean;
  run: (action: Action, tool: Tool, path?: string) => Promise<boolean>;
  openEnvironment: () => void;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const editing = draft !== null;
  const canStart = tool.managed && !tool.owned &&
    ["未运行", "已停止", "未启动"].includes(tool.running);
  const canStop = tool.managed && tool.owned;
  return (
    <section className="panel tc-info" aria-label="工具详情">
      <header>
        <div>
          <h2>{tool.name}</h2>
          <p>{tool.purpose}</p>
        </div>
        <button className="primary" disabled={!!busy || editing}
          onClick={() => void run("test", tool)}>
          <Plug size={16} />{busy === "test" ? "正在测试" : "测试连接"}
        </button>
      </header>
      <dl className="tc-stages">
        {stages.map(([key, label]) => (
          <div key={key}>
            <dt>{label}</dt>
            <dd><Status value={tool[key]} /></dd>
          </div>
        ))}
      </dl>
      {/部分/.test(tool.business) && (
        <div className="notice warn">仅部分结果已核验，请查看检查详情，确认尚未核对的内容。</div>
      )}
      {/未知|unknown/i.test(statusLabel(tool.business)) && (
        <div className="notice warn">业务结果未知。请先核对原请求和回执，避免重复提交。</div>
      )}
      <dl className="tc-meta">
        <div><dt>所在环境</dt><dd>{tool.environment || "未知"}</dd></div>
        <div><dt>版本</dt><dd>{tool.version || "未识别"}</dd></div>
        <div><dt>路径</dt><dd><code>{tool.path || "未配置"}</code></dd></div>
      </dl>
      {tool.configurable && (editing ? (
        <form className="tc-editor" onSubmit={async event => {
          event.preventDefault();
          const path = draft.trim();
          if (!busy && path && await run("save", tool, path)) setDraft(null);
        }}>
          <label htmlFor="tc-path">工具路径</label>
          <input id="tc-path" autoFocus autoComplete="off" spellCheck={false}
            disabled={!!busy} value={draft} onChange={e => setDraft(e.target.value)} />
          <p>保存路径不会启动工具。确认路径可信后，点击「测试连接」检查可用性。</p>
          <div className="buttons">
            <button type="submit" className="primary"
              disabled={!!busy || !draft.trim() || draft.trim() === tool.path}>保存路径</button>
            <button type="button" className="action" disabled={!!busy}
              onClick={() => setDraft(null)}>取消</button>
            <button type="button" className="link-button" disabled={!!busy}
              onClick={async () => { if (await run("reset", tool)) setDraft(null); }}>
              <RotateCcw size={14} />恢复默认路径
            </button>
          </div>
        </form>
      ) : (
        <button className="link-button" disabled={!!busy || tool.owned}
          onClick={() => setDraft(tool.path)}>
          <Pencil size={14} />配置路径
        </button>
      ))}
      {tool.managed && (
        <div className="tc-process">
          <p>{tool.owned ? "此实例由当前 Studio 启动。" :
            canStart ? "启动后，由当前 Studio 管理此实例。" : "当前 Studio 未持有此实例，无法停止。"}</p>
          {canStart && <button className="action" disabled={!!busy || stale || editing}
            onClick={() => void run("start", tool)}><Play size={14} />启动</button>}
          {canStop && <button className="action" disabled={!!busy || stale}
            onClick={() => void run("stop", tool)}><Square size={14} />停止</button>}
        </div>
      )}
      {tool.details.length > 0 && (
        <section className="tc-evidence">
          <h3>检查详情</h3>
          <ul>{tool.details.map((line, i) => <li key={i}>{line}</li>)}</ul>
        </section>
      )}
      {tool.advice && (
        <section className="tc-evidence">
          <h3>处理建议</h3>
          <p>{tool.advice}</p>
          <button className="link-button" onClick={openEnvironment}>
            环境与组件 <ArrowRight size={14} />
          </button>
        </section>
      )}
    </section>
  );
}

export function ToolCenter({ openEnvironment }: { openEnvironment: () => void }) {
  const [report, setReport] = useState<Report | null>(null);
  const [selected, setSelected] = useState("");
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState("");
  const [showLogs, setShowLogs] = useState(false);
  const [busy, setBusy] = useState<Action | null>(null);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const inFlight = useRef(false);
  async function run(action: Action, tool?: Tool, path = "") {
    if (inFlight.current) return false;
    inFlight.current = true;
    setBusy(action);
    setError("");
    const prefix = tool ? tool.name + " · " : "";
    setMessage(prefix + pendingText[action] + "…");
    try {
      const result = await invoke<Report>("tool_center", { action, id: tool?.id ?? "", path });
      setReport(result);
      const changed = action === "save" || action === "reset";
      const hint = changed && !result.message.includes("测试连接") ? "请点击「测试连接」核验新路径。" : "";
      const text = [result.message, hint].filter(Boolean).join(" ");
      setMessage(text && !text.startsWith(prefix) ? prefix + text : text);
      return true;
    } catch (cause) {
      setMessage("");
      setError(prefix + "操作未完成。" + String(cause) + " 请检查环境并刷新工具状态。");
      return false;
    } finally {
      setBusy(null);
      inFlight.current = false;
    }
  }

  useEffect(() => { void run("scan"); }, []);
  const items = report?.items ?? [];
  const categories = Array.from(new Set(items.map(item => item.category)));
  const needle = query.trim().toLowerCase();
  const matches = items.filter(item =>
    (!category || item.category === category) &&
    [item.name, item.purpose, item.environment, item.category, item.id]
      .some(value => value.toLowerCase().includes(needle)));
  const selectedTool = matches.find(item => item.id === selected) ?? matches[0];

  return (
    <div className="tool-center">
      <header className="page-head">
        <div>
          <h1>工具管理</h1>
          <p>检查工具是否可用，分别查看 MCP 调用和业务核验结果。</p>
        </div>
        <div className="buttons">
          <button className="action" aria-expanded={showLogs} aria-controls="tc-logs"
            onClick={() => setShowLogs(!showLogs)}><FileText size={16} />脱敏日志</button>
          <button className="action" disabled={!!busy} onClick={() => void run("scan")}>
            <RefreshCw size={16} />{busy === "scan" ? "刷新中" : "刷新"}
          </button>
        </div>
      </header>
      <section hidden={!showLogs} id="tc-logs" className="panel">
        <h3>工具管理 · 脱敏日志</h3>
        <pre>{report?.logs.join("\n") || "暂无日志"}</pre>
      </section>
      {report && (
        <div className="tc-summary">
          <span>共 <b>{items.length}</b> 项</span>
          <span>已安装 <b>{items.filter(t => t.installed === "已安装").length}</b></span>
          <span>已连接或可调用 <b>{items.filter(t => ["已连接", "可调用"].includes(t.connection)).length}</b></span>
          <span>业务部分核验 <b>{items.filter(t => t.business.includes("部分")).length}</b></span>
          <small>{error ? "上次更新" : "更新于"} {report.updated}</small>
        </div>
      )}
      {error ? <div role="alert" className="notice warn">{error}{report && " 以下保留上次检查结果。"}</div>
        : <p role="status" className="tc-message">{message}</p>}
      {report && (
        <div className="tc-layout" aria-busy={!!busy}>
          <div className="panel tc-list">
            <div className="tc-filters">
              <label>
                <Search size={15} aria-hidden="true" />
                <input type="search" value={query} disabled={!!busy}
                  onChange={event => setQuery(event.target.value)}
                  aria-label="搜索工具、用途或环境" placeholder="搜索工具、用途或环境" />
              </label>
              <select aria-label="工具分组" value={category} disabled={!!busy}
                onChange={event => setCategory(event.target.value)}>
                <option value="">全部分组（{items.length}）</option>
                {categories.map(group => <option key={group} value={group}>{group}</option>)}
              </select>
            </div>
            <nav aria-label="选择工具" className="tc-options">
              {categories.map(group => {
                const rows = matches.filter(item => item.category === group);
                if (!rows.length) return null;
                return (
                  <section key={group}>
                    <h3>{group} <span>{rows.length}</span></h3>
                    {rows.map(tool => (
                      <button key={tool.id} disabled={!!busy}
                        aria-pressed={selectedTool?.id === tool.id}
                        onClick={() => setSelected(tool.id)}>
                        <span>
                          <strong>{tool.name}</strong>
                          <small>{tool.environment}</small>
                          <span className="tc-indicators">
                            <Status value={tool.installed} />
                            <Status value={tool.connection} />
                            {/部分|未知|unknown/i.test(tool.business) &&
                              <Status value={"业务" + statusLabel(tool.business)} />}
                          </span>
                        </span>
                        <ChevronRight size={15} aria-hidden="true" />
                      </button>
                    ))}
                  </section>
                );
              })}
            </nav>
          </div>
          {selectedTool ? (
            <ToolInfo key={selectedTool.id} tool={selectedTool} busy={busy} stale={!!error}
              run={run} openEnvironment={openEnvironment} />
          ) : (
            <div className="panel tc-empty">
              <p>{items.length ? "没有匹配的工具。" : "暂未读取到工具，请刷新检查。"}</p>
              {items.length > 0 && <button className="link-button"
                onClick={() => { setCategory(""); setQuery(""); }}>清除筛选</button>}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
