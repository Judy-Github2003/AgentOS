import { invoke } from "@tauri-apps/api/core";
import { BookOpen, FileCheck2, RefreshCw, Search, Workflow } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { CopyAction, Feedback } from "./studio-pages";
import "./pad.css";

type Health = {
  installed: boolean;
  cliVersion: string;
  packageVersion: string;
  path: string;
  mcpConnected: boolean;
  mcpVersion: string;
  toolCount: number;
  integrationEnabled: boolean | null;
  disabledByAdministrator: boolean | null;
  validatorReady: boolean;
  actionCount: number;
  connectorCount: number;
  businessVerified: boolean;
  advice: string;
  studioPath: string;
};
type SearchResult = {
  total: number;
  items: { name: string; description: string; syntax: string }[];
};
type Validation = {
  valid: boolean;
  executed: false;
  diagnostics: { line: number | null; message: string }[];
};
const maxBytes = 128 * 1024;
function pad<T>(action: "status" | "search" | "validate", input = "") {
  return invoke<T>("pad_center", { action, input });
}
function SettingsCheck() {
  const [note, setNote] = useState("");
  const [loading, setLoading] = useState(false);
  async function check() {
    setLoading(true);
    try {
      const r = await invoke<{ scan?: { sampled: number; offscreenSkipped: number; complete: boolean }; settingsPanelOpen: boolean | null; candidateCount: number; candidateActionable: boolean }>("desktop_center", {action: "pad", args: {}});
      if (!r.scan) throw Error();
      const state = r.settingsPanelOpen === true ? "设置面板已开" : r.settingsPanelOpen === false ? "请先打开设置面板" : "面板状态未确认";
      const target = r.candidateActionable ? "已识别可操作的候选项" : "代理集成开关位置未确认";
      setNote(state + "。检查了 " + r.scan.sampled + " 个节点，其中 " + r.scan.offscreenSkipped + " 个在屏幕外。" + (r.scan.complete ? "" : "仅部分可读。") + "候选 " + r.candidateCount + " 个，" + target + "。未修改设置。");
    } catch {
      setNote("请打开一个 Power Automate 主窗口，展开设置后重新检查。");
    } finally { setLoading(false); }
  }
  return <div><button className="action" disabled={loading} onClick={check}>{loading ? "检查中…" : "只读检查设置面板"}</button>
    {note && <p role="status">{note}</p>}</div>;
}
function Summary({ health: h }: { health: Health }) {
  const integration = h.disabledByAdministrator
    ? "管理员已禁用"
    : h.integrationEnabled == null
      ? "未确认"
      : h.integrationEnabled ? "已开启" : "未开启";
  const config = JSON.stringify({
    mcpServers: {
      "agentos-windows": { command: h.studioPath, args: ["--pad-mcp"] },
    },
  }, null, 2);
  return (
    <section className="panel pad-card" aria-label="微软桌面自动化状态">
      <header className="panel-heading">
        <div className="service-title">
          <span className="client-icon large"><Workflow size={23} /></span>
          <div>
            <h2>Power Automate Desktop</h2>
            <p>{h.installed ? "已安装" : "未检测到安装"}{h.packageVersion && " · " + h.packageVersion}</p>
          </div>
        </div>
        {h.studioPath && <CopyAction label="复制 MCP 配置" text={config} />}
      </header>
      <dl className="pad-metrics">
        <div>
          <dt>微软 MCP</dt>
          <dd data-tone={h.mcpConnected ? "ok" : "warn"}>
            {h.mcpConnected ? "已连通 · " + h.toolCount + " 个工具" : "未连通"}
          </dd>
        </div>
        <div>
          <dt>与代理集成</dt>
          <dd data-tone={h.integrationEnabled && !h.disabledByAdministrator ? "ok" : "warn"}>{integration}</dd>
        </div>
        <div>
          <dt>本机文档与校验器</dt>
          <dd data-tone={h.validatorReady ? "ok" : "warn"}>{h.validatorReady ? "已就绪" : "未就绪"}</dd>
        </div>
        <div>
          <dt>业务结果</dt>
          <dd>{h.businessVerified ? "已核验" : "未核验"}</dd>
        </div>
      </dl>
      {h.installed && <SettingsCheck />}
      {h.advice && (
        <div className={"notice" + (h.integrationEnabled && h.validatorReady ? "" : " warn")} role="status">
          {h.advice}
        </div>
      )}
      <details>
        <summary>版本、路径与 AI 接入说明</summary>
        <p>命令行 {h.cliVersion || "版本未知"} · 微软 MCP {h.mcpVersion || "版本未知"}</p>
        {h.path && <code className="path-box">{h.path}</code>}
        <p>把配置合并到 AI 客户端的 mcpServers 中，保留已有服务。AgentOS 仅提供状态查询、动作搜索和脚本校验，不会运行桌面流程。</p>
      </details>
    </section>
  );
}

function ActionSearch({ available }: { available: boolean }) {
  const [query, setQuery] = useState("");
  const [result, setResult] = useState<SearchResult | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function search() {
    if (busy || !available || !query.trim()) return;
    setBusy(true);
    setResult(null);
    setError("");
    try {
      setResult(await pad<SearchResult>("search", query.trim()));
    } catch {
      setError("读取本机动作目录失败。请刷新状态，确认安装完整后重试。");
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <form className="pad-search" onSubmit={(event) => { event.preventDefault(); void search(); }}>
        <label>
          <Search size={17} />
          <input
            aria-label="动作关键词"
            type="search"
            placeholder="搜索动作名称或说明"
            maxLength={100}
            autoComplete="off"
            value={query}
            disabled={!available || busy}
            onChange={(event) => {
              setQuery(event.target.value);
              setError("");
              setResult(null);
            }}
          />
        </label>
        <button type="submit" className="primary" disabled={busy || !available || !query.trim()}>
          {busy ? "搜索中…" : "搜索动作"}
        </button>
      </form>
      <Feedback error text={error} />
      {result && (
        <div className="pad-results">
          <p role="status">
            {result.total
              ? "共 " + result.total + " 项" + (result.total > result.items.length ? "，显示前 " + result.items.length + " 项" : "")
              : "没有找到匹配的动作。请缩短关键词或使用英文动作名称。"}
          </p>
          {result.items.map((item, index) => (
            <details key={index}>
              <summary>{item.name}</summary>
              {item.description && <p>{item.description}</p>}
              {item.syntax && <pre>{item.syntax}</pre>}
            </details>
          ))}
        </div>
      )}
    </>
  );
}

function RobinCheck({ available }: { available: boolean }) {
  const field = useRef<HTMLTextAreaElement>(null);
  const [bytes, setBytes] = useState(0);
  const [ready, setReady] = useState(false);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<Validation | null>(null);
  const [error, setError] = useState("");
  function changed() {
    const value = field.current?.value || "";
    setBytes(new Blob([value]).size);
    setReady(Boolean(value.trim()));
    setResult(null);
    setError("");
  }
  async function check() {
    if (!field.current || busy || !available || !ready || bytes > maxBytes) return;
    setBusy(true);
    setError("");
    setResult(null);
    try {
      const data = await pad<Validation>("validate", field.current.value);
      if (data.executed !== false) throw new Error();
      setResult(data);
    } catch {
      setError("未取得校验结果。请刷新本机状态，确认校验器已就绪。");
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="pad-check">
      <p>仅检查 Robin 桌面流程脚本，不执行。请移除密码和业务数据，切换页面或工具会清空文本。</p>
      <textarea
        aria-label="Robin 脚本"
        ref={field}
        disabled={busy || !available}
        placeholder="粘贴完整的 Robin 脚本"
        autoComplete="off"
        spellCheck={false}
        onChange={changed}
      />
      <div className="buttons">
        <button className="primary" disabled={!available || !ready || busy || bytes > maxBytes} onClick={check}>
          {busy ? "校验中…" : "校验脚本"}
        </button>
        <button className="action" disabled={busy || !bytes} onClick={() => {
          if (field.current) field.current.value = "";
          changed();
        }}>清空</button>
        <small>{(bytes / 1024).toFixed(1)} / 128 KiB</small>
      </div>
      <Feedback error text={bytes > maxBytes ? "脚本超过 128 KiB，请缩短后重试。" : error} />
      {result && (
        <>
          <Feedback error={!result.valid} text={result.valid ? "校验通过，未运行流程。" : "校验未通过，未运行流程。"} />
          {!!result.diagnostics.length && (
            <ul>
              {result.diagnostics.map((d, index) => (
                <li key={index}>{d.line != null && "第 " + d.line + " 行 · "}{d.message}</li>
              ))}
            </ul>
          )}
        </>
      )}
    </div>
  );
}

export function WindowsAutomationPage() {
  const [health, setHealth] = useState<Health | null>(null);
  const [error, setError] = useState("");
  const [tab, setTab] = useState<"search" | "validate">("search");
  const [busy, setBusy] = useState(false);
  async function refresh() {
    setBusy(true);
    setError("");
    try {
      setHealth(await pad<Health>("status"));
    } catch {
      setHealth(null);
      setError("无法读取本机状态。请检查 Power Automate Desktop 的安装和命令行访问权限，再点「刷新状态」。");
    } finally {
      setBusy(false);
    }
  }
  useEffect(() => { void refresh(); }, []);
  return (
    <div className="pad-page">
      <header className="page-head">
        <div>
          <h1>Windows 自动化</h1>
          <p>检查本机连接，查找可用动作，校验桌面流程。</p>
        </div>
        <button className="action" disabled={busy} onClick={refresh}>
          <RefreshCw size={16} />{busy ? "检测中…" : "刷新状态"}
        </button>
      </header>
      <Feedback error text={error} />
      {health && (
        <>
          <Summary health={health} />
          <section className="panel pad-card" aria-label="桌面流程工具">
            <header className="panel-heading">
              <div className="segments" role="group" aria-label="本机工具">
                <button aria-pressed={tab === "search"} onClick={() => setTab("search")}>
                  <BookOpen size={15} />动作目录
                </button>
                <button aria-pressed={tab === "validate"} onClick={() => setTab("validate")}>
                  <FileCheck2 size={15} />脚本校验
                </button>
              </div>
              {health.validatorReady && <p>{health.actionCount} 个动作 · {health.connectorCount} 个云连接器操作</p>}
            </header>
            {!health.validatorReady && <p className="pad-unavailable">本机文档或校验器未就绪，请按提示检查后刷新。</p>}
            {tab === "search" ? <ActionSearch available={health.validatorReady} /> : <RobinCheck available={health.validatorReady} />}
          </section>
        </>
      )}
    </div>
  );
}
