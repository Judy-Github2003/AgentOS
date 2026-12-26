import { invoke } from "@tauri-apps/api/core";
import {
  Activity,
  BookOpen,
  Compass,
  PackageOpen,
  ArrowRight,
  Cable,
  Check,
  ChevronRight,
  CircleHelp,
  Code2,
  Command,
  Copy,
  FileCog,
  FolderOpen,
  ListTree,
  Workflow,
  MousePointer2,
  Network,
  Play,
  Plug,
  RefreshCw,
  RotateCcw,
  Server,
  Settings2,
  SlidersHorizontal,
  Sparkles,
  Terminal,
  Wrench,
  X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { version } from "../package.json";
import { EnvironmentPage } from "./environment";
import { DiagnosticsPage } from "./diagnostics";
import { ToolCenter } from "./tool-center";

import { DiscoveryPage, ReleasePage } from "./studio-pages";
import { NotionPage } from "./notion";
import { DesktopPage } from "./desktop";
import { RemotePage } from "./remote";
import { WindowsAutomationPage } from "./pad";
import "./studio-colors.css";

const clients = [
  {
    id: "codex",
    name: "Codex",
    note: "OpenAI",
    icon: Terminal,
    tone: "codex",
    user: true,
    format: "TOML",
  },
  {
    id: "deepseek",
    name: "DeepSeek Harness",
    note: "DeepSeek",
    icon: Sparkles,
    tone: "deepseek",
    user: false,
    format: "YAML",
  },
  {
    id: "claude",
    name: "Claude Code",
    note: "Anthropic",
    icon: Command,
    tone: "claude",
    user: true,
    format: "JSON",
  },
] as const;
const pages = [
  { id: "clients", label: "AI 客户端", icon: Settings2 },
  { id: "service", label: "AgentOS MCP", icon: Plug },
  { id: "notion", label: "Notion 技能库", icon: BookOpen },
  { id: "discovery", label: "系统发现", icon: Compass },
  { id: "desktop", label: "桌面助手", icon: MousePointer2 },
  { id: "remote", label: "远程设备", icon: Network },
  { id: "pad", label: "Windows 自动化", icon: Workflow },
  { id: "tools", label: "工具管理", icon: Wrench },
  { id: "environment", label: "环境与组件", icon: SlidersHorizontal },
  { id: "diagnostics", label: "底层诊断", icon: Activity },
  { id: "release", label: "版本更新", icon: PackageOpen },
  { id: "guide", label: "使用说明", icon: CircleHelp },
] as const;
const endpoint = "http://127.0.0.1:8765/mcp";
type Host = (typeof clients)[number]["id"];
type Page = (typeof pages)[number]["id"];
type Scope = "user" | "pilot";
type ServiceState =
  | "checking"
  | "ready"
  | "stopped"
  | "disconnected"
  | "unavailable";
type Profile = {
  path: string;
  changed: boolean;
  configured?: boolean;
  backup: boolean;
  preview: string;
};
type Feedback = { type: "good" | "warn"; text: string; raw?: string };

async function control<T>(
  action: string,
  bundle?: object | string,
): Promise<T> {
  const raw = await invoke<string>("control", {
    action,
    bundle:
      typeof bundle === "string"
        ? bundle
        : bundle
          ? JSON.stringify(bundle)
          : null,
  });
  return JSON.parse(raw) as T;
}
function readHealth(result: {
  isError?: boolean;
  structuredContent?: {
    ok: boolean;
    result?: { version?: string };
    code?: string;
  };
}) {
  const answer = result.structuredContent;
  if (result.isError || !answer?.ok)
    throw Error(answer?.code ?? "无法读到服务状态");
  return answer.result?.version ?? "";
}
const serviceNames: Record<ServiceState, string> = {
  checking: "正在检查",
  ready: "服务已就绪",
  stopped: "服务未启动",
  disconnected: "等待连接",
  unavailable: "环境待检查",
};

const profileKey = (host: Host, scope: Scope) => host + ":" + scope;

function Pill({
  text,
  tone = "quiet",
}: {
  text: string;
  tone?: "quiet" | "good" | "warn";
}) {
  return (
    <span className={`pill ${tone}`}>
      <i aria-hidden="true" />
      {text}
    </span>
  );
}

function ProfileState({ profile }: { profile?: Profile }) {
  if (!profile) return <Pill text="待检查" />;
  if (!profile.changed) return <Pill text="已写入" tone="good" />;
  return <Pill text={profile.configured ? "可更新" : "待写入"} tone="warn" />;
}

function Notice({ message }: { message: Feedback }) {
  return (
    <div
      className={`notice ${message.type}`}
      role={message.type === "warn" ? "alert" : "status"}
    >
      {message.type === "good" ? (
        <Check size={17} aria-hidden="true" />
      ) : (
        <CircleHelp size={17} aria-hidden="true" />
      )}
      <div>
        {message.text}
        {message.raw && (
          <details>
            <summary>查看诊断信息</summary>
            <pre>{message.raw}</pre>
          </details>
        )}
      </div>
    </div>
  );
}

function useCopy() {
  const [copied, setCopied] = useState<"none" | "yes" | "manual">("none");
  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopied("yes");
    } catch {
      setCopied("manual");
    }
  }
  return { copied, copy, reset: () => setCopied("none") };
}

function Confirm({
  mode,
  path,
  onClose,
  onAccept,
}: {
  mode: "apply" | "rollback";
  path: string;
  onClose: () => void;
  onAccept: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  const apply = mode === "apply";
  return (
    <dialog ref={dialog} onCancel={onClose} aria-labelledby="confirm-title">
      <div className="panel-heading">
        <h2 id="confirm-title">
          {apply ? "写入 AgentOS MCP 配置？" : "恢复上一份 AgentOS 配置？"}
        </h2>
        <button className="icon-button" aria-label="关闭" onClick={onClose}>
          <X size={18} />
        </button>
      </div>
      <p>
        {apply
          ? "将 AgentOS MCP 条目保存到这个文件。已有的设置会保留，并备份这次涉及的原配置。"
          : "将这个文件中的 AgentOS 条目恢复到上次保存前的版本。"}
      </p>
      <code className="path-box">{path}</code>
      <div className="buttons dialog-buttons">
        <button className="action" autoFocus onClick={onClose}>
          取消
        </button>
        <button className="primary" onClick={onAccept}>
          {apply ? "确认写入" : "确认恢复"}
        </button>
      </div>
    </dialog>
  );
}

function App() {
  const [page, setPage] = useState<Page>("clients");
  const [environmentOpened, setEnvironmentOpened] = useState(false);
  const [notionOpened, setNotionOpened] = useState(false);
  const [discoveryOpened, setDiscoveryOpened] = useState(false);
  const [releaseOpened, setReleaseOpened] = useState(false);
  const [toolsOpened, setToolsOpened] = useState(false);
  const [diagnosticsOpened, setDiagnosticsOpened] = useState(false);
  const [remoteOpened, setRemoteOpened] = useState(false);
  const [host, setHost] = useState<Host>("codex");
  const [scopes, setScopes] = useState<Record<Host, Scope>>({
    codex: "user",
    deepseek: "pilot",
    claude: "user",
  });
  const [profiles, setProfiles] = useState<Record<string, Profile>>({});
  const [profileError, setProfileError] = useState("");
  const [service, setService] = useState<ServiceState>("checking");
  const [serviceError, setServiceError] = useState("");
  const [runtime, setRuntime] = useState("");
  const [busy, setBusy] = useState("");
  const [previewOpen, setPreviewOpen] = useState(false);
  const [confirm, setConfirm] = useState<"apply" | "rollback" | null>(null);
  const [message, setMessage] = useState<Feedback | null>(null);
  const [tools, setTools] = useState<
    { name: string; description?: string; inputSchema?: unknown }[] | null
  >(null);
  const { copied, copy, reset } = useCopy();
  const client = clients.find((item) => item.id === host)!;
  const scope = scopes[host];
  const activeProfile = profiles[profileKey(host, scope)];
  const nav = pages.find((item) => item.id === page)!;

  async function profileAction(
    action: "preview" | "apply" | "rollback",
    who: Host,
    target: Scope,
  ) {
    const info = await control<Profile>(
      target === "user" ? "profile-user" : "profile",
      { host: who, mode: action },
    );
    setProfiles((old) => ({ ...old, [profileKey(who, target)]: info }));
    return info;
  }

  async function refreshService(start = false) {
    setService("checking");
    setServiceError("");
    try {
      if (start) {
        await control("start");
        await control("gateway-start");
      }
      const local = await control<{
        registered: boolean;
        managed: boolean;
        running: boolean;
      }>("status");
      if (!local.registered || !local.managed) {
        setRuntime("");
        setService("unavailable");
        return;
      }
      if (!local.running) {
        setRuntime("");
        setService("stopped");
        return;
      }
      try {
        const answer = await control<Parameters<typeof readHealth>[0]>(
          "client-http",
          { action: "call", tool: "runtime.health" },
        );
        setRuntime(readHealth(answer));
        setService("ready");
      } catch (error) {
        setRuntime("");
        setService("disconnected");
        setServiceError(String(error));
      }
    } catch (error) {
      setRuntime("");
      setService("unavailable");
      setServiceError(String(error));
    }
  }

  useEffect(() => {
    void refreshService();
    for (const item of clients) {
      const target = item.user ? "user" : "pilot";
      if (item.id !== "codex")
        void profileAction("preview", item.id, target).catch(() => {});
    }
  }, []);

  useEffect(() => {
    let active = true;
    setProfileError("");
    setPreviewOpen(false);
    setMessage(null);
    profileAction("preview", host, scope).catch((error) => {
      if (active) setProfileError(String(error));
    });
    return () => {
      active = false;
    };
  }, [host, scope]);

  function go(target: Page) {
    if (target === "notion") setNotionOpened(true);
    if (target === "discovery") setDiscoveryOpened(true);
    if (target === "release") setReleaseOpened(true);
    if (target === "tools") setToolsOpened(true);
    if (target === "environment") setEnvironmentOpened(true);
    if (target === "diagnostics") setDiagnosticsOpened(true);
    if (target === "remote") setRemoteOpened(true);
    setPage(target);
    setMessage(null);
    reset();
    window.scrollTo(0, 0);
  }
  async function apply(action: "apply" | "rollback") {
    setConfirm(null);
    setBusy(action);
    setMessage(null);
    try {
      await profileAction(action, host, scope);
      await profileAction("preview", host, scope);
      setMessage({
        type: "good",
        text:
          action === "apply"
            ? "配置已保存。请在目标客户端刷新 MCP 工具，或重新启动该客户端。"
            : "已恢复上一份 AgentOS 配置。请刷新目标客户端。",
      });
    } catch (error) {
      setMessage({
        type: "warn",
        text: "配置操作未完成。请查看诊断信息后再试。",
        raw: String(error),
      });
    } finally {
      setBusy("");
    }
  }
  async function testConnection() {
    setBusy("test");
    setMessage(null);
    try {
      const answer = await control<Parameters<typeof readHealth>[0]>(
        "profile-test",
        host,
      );
      const current = readHealth(answer);
      setService("ready");
      setRuntime(current);
      setMessage({
        type: "good",
        text: `${client.name} 的接入身份已通过 AgentOS MCP 连接测试。若刚写入配置，请在客户端刷新 MCP 工具。`,
      });
    } catch (error) {
      setMessage({
        type: "warn",
        text: "连接测试未通过。请先到「AgentOS MCP」检查本机服务。",
        raw: String(error),
      });
    } finally {
      setBusy("");
    }
  }
  async function loadTools() {
    setBusy("tools");
    setMessage(null);
    try {
      const result = await control<{ tools: typeof tools }>("client-http", {
        action: "list",
      });
      setTools(result.tools ?? []);
    } catch (error) {
      setMessage({
        type: "warn",
        text: "暂时读不到工具目录。请检查本机服务。",
        raw: String(error),
      });
    } finally {
      setBusy("");
    }
  }

  return (
    <div className="app-shell" data-service={service}>
      <a className="sr-only focus-link" href="#main-content">
        跳到主要内容
      </a>
      <aside className="sidebar">
        <button
          className="brand"
          onClick={() => go("clients")}
          aria-label="AgentOS MCP 控制台"
        >
          <span className="brand-mark">
            <Cable size={23} strokeWidth={1.8} aria-hidden="true" />
          </span>
          <span>
            AgentOS<span className="brand-sub">MCP 控制台</span>
          </span>
        </button>
        <nav aria-label="主导航" className="sidebar-nav">
          {pages.map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              data-page={id}
              title={label}
              aria-label={label}
              aria-current={page === id ? "page" : undefined}
              onClick={() => go(id)}
            >
              <Icon size={19} strokeWidth={1.8} aria-hidden="true" />
              <span>{label}</span>
            </button>
          ))}
        </nav>
        <div className="sidebar-footer">
          <Pill
            text={serviceNames[service]}
            tone={service === "ready" ? "good" : "quiet"}
          />
          <small>Studio {version}</small>
        </div>
      </aside>
      <div className="app-body">
        <div className="topbar">
          <span>{nav.label}</span>
          <div className="topbar-actions">
            <span className="endpoint-tag">
              <span className="endpoint-dot" />
              AgentOS MCP
            </span>
            <button
              className="icon-button"
              aria-label="重新检查本机服务"
              title="重新检查本机服务"
              disabled={service === "checking" || !!busy}
              onClick={() => void refreshService()}
            >
              <RefreshCw size={16} />
            </button>
          </div>
        </div>
        <main id="main-content" className="content">
          {page === "clients" && (
            <>
              <header className="page-head">
                <div>
                  <h1>AI 客户端</h1>
                  <p>把 AgentOS MCP 接入你使用的 AI 客户端。</p>
                </div>
                <button className="action" onClick={() => go("guide")}>
                  <CircleHelp size={16} />
                  怎么接入
                </button>
              </header>
              {service !== "ready" && service !== "checking" && (
                <div className="service-nudge">
                  <span>
                    {serviceNames[service]}
                    。配置可以先保存，启动服务后即可测试。
                  </span>
                  <button className="link-button" onClick={() => go("service")}>
                    检查服务 <ArrowRight size={15} />
                  </button>
                </div>
              )}
              <div className="config-grid">
                <nav className="client-list" aria-label="选择 AI 客户端">
                  {clients.map(({ id, name, note, icon: Icon, tone }) => (
                    <button
                      key={id}
                      className="client-option"
                      aria-pressed={host === id}
                      disabled={!!busy || !!confirm}
                      onClick={() => setHost(id)}
                    >
                      <span className={`client-icon ${tone}`}>
                        <Icon size={21} strokeWidth={1.8} />
                      </span>
                      <span className="client-label">
                        <strong>{name}</strong>
                        <small>{note}</small>
                      </span>
                      <ChevronRight
                        className="client-arrow"
                        size={16}
                        aria-hidden="true"
                      />
                    </button>
                  ))}
                </nav>
                <section className="panel profile-panel">
                  <header className="profile-head">
                    <span className={`client-icon large ${client.tone}`}>
                      <client.icon size={23} />
                    </span>
                    <div>
                      <h2>{client.name}</h2>
                      <p>配置 AgentOS MCP</p>
                    </div>
                    <ProfileState profile={activeProfile} />
                  </header>
                  <div className="profile-body">
                    <div className="target-row">
                      <div>
                        <h3>写入位置</h3>
                        <p>
                          {client.user
                            ? "选择日常使用的客户端配置或试点配置。"
                            : "生成补丁后，将它应用到所用的 Harness Profile。"}
                        </p>
                      </div>
                      {client.user && (
                        <div
                          className="segments"
                          role="group"
                          aria-label="写入位置"
                        >
                          <button
                            disabled={!!busy}
                            aria-pressed={scope === "user"}
                            onClick={() =>
                              setScopes({ ...scopes, [host]: "user" })
                            }
                          >
                            当前用户
                          </button>
                          <button
                            disabled={!!busy}
                            aria-pressed={scope === "pilot"}
                            onClick={() =>
                              setScopes({ ...scopes, [host]: "pilot" })
                            }
                          >
                            试点
                          </button>
                        </div>
                      )}
                    </div>
                    {activeProfile ? (
                      <div className="path-row">
                        <FolderOpen size={17} aria-hidden="true" />
                        <code>{activeProfile.path}</code>
                        <span className="format">{client.format}</span>
                      </div>
                    ) : (
                      <p role="status">
                        {profileError
                          ? "暂时无法读取配置。"
                          : "正在检查配置文件…"}
                      </p>
                    )}
                    <dl className="connection-summary">
                      <div>
                        <dt>服务名称</dt>
                        <dd>agentos</dd>
                      </div>
                      <div>
                        <dt>连接方式</dt>
                        <dd>
                          {host === "codex" && scope === "pilot"
                            ? "HTTP"
                            : "本机桥接"}
                        </dd>
                      </div>
                      <div>
                        <dt>服务地址</dt>
                        <dd>127.0.0.1:8765</dd>
                      </div>
                    </dl>
                    {profileError && (
                      <Notice
                        message={{
                          type: "warn",
                          text: "读取配置失败。可以切换到试点配置，或交给维护人员处理。",
                          raw: profileError,
                        }}
                      />
                    )}
                    {message && <Notice message={message} />}
                    <div className="buttons config-actions">
                      <button
                        className="primary"
                        disabled={
                          !activeProfile || !!busy || !activeProfile.changed
                        }
                        onClick={() => setConfirm("apply")}
                      >
                        <FileCog size={16} />
                        {scope === "pilot" ? "保存试点配置" : "写入配置"}
                      </button>
                      <button
                        className="action"
                        disabled={!!busy || !activeProfile}
                        aria-expanded={previewOpen}
                        onClick={() => setPreviewOpen(!previewOpen)}
                      >
                        <Code2 size={16} />
                        {previewOpen ? "收起预览" : "预览配置"}
                      </button>
                      <button
                        className="action"
                        disabled={!!busy || service === "checking"}
                        onClick={() => void testConnection()}
                      >
                        <Plug size={16} />
                        {busy === "test" ? "正在测试" : "测试连接"}
                      </button>
                      {activeProfile?.backup && (
                        <button
                          className="link-button"
                          disabled={!!busy}
                          onClick={() => setConfirm("rollback")}
                        >
                          <RotateCcw size={15} />
                          恢复上一份
                        </button>
                      )}
                    </div>
                    {previewOpen && activeProfile && (
                      <div className="preview">
                        <div className="panel-heading">
                          <h3>将写入的 AgentOS 条目</h3>
                          <button
                            className="link-button"
                            onClick={() => void copy(activeProfile.preview)}
                          >
                            <Copy size={15} />
                            {copied === "yes" ? "已复制" : "复制配置"}
                          </button>
                        </div>
                        <pre>{activeProfile.preview}</pre>
                        {copied === "manual" && (
                          <p role="status">可以选中配置文本后按 Ctrl+C。</p>
                        )}
                      </div>
                    )}
                  </div>
                  <footer className="profile-foot">
                    <span>写入后，在客户端刷新 MCP 工具列表。</span>
                    <button className="link-button" onClick={() => go("guide")}>
                      接入说明 <ArrowRight size={15} />
                    </button>
                  </footer>
                </section>
              </div>
            </>
          )}
          {page === "service" && (
            <>
              <header className="page-head">
                <div>
                  <h1>AgentOS MCP</h1>
                  <p>查看本机服务和它提供的 MCP 工具。</p>
                </div>
              </header>
              <section className="panel service-card">
                <div className="panel-heading">
                  <div className="service-title">
                    <span className="client-icon codex large">
                      <Server size={22} />
                    </span>
                    <div>
                      <h2>AgentOS</h2>
                      <p>{runtime ? `服务版本 ${runtime}` : "本机 MCP 服务"}</p>
                    </div>
                  </div>
                  <Pill
                    text={serviceNames[service]}
                    tone={service === "ready" ? "good" : "warn"}
                  />
                </div>
                <div className="path-row">
                  <Plug size={17} />
                  <code>{endpoint}</code>
                  <button
                    className="link-button"
                    onClick={() => void copy(endpoint)}
                  >
                    <Copy size={15} />
                    {copied === "yes" ? "已复制" : "复制地址"}
                  </button>
                </div>
                {copied === "manual" && (
                  <p role="status">可以选中服务地址手动复制。</p>
                )}
                {service === "unavailable" && (
                  <p>如尚未安装本机服务，请按试点安装说明准备环境。</p>
                )}
                {serviceError && (
                  <details>
                    <summary>查看诊断信息</summary>
                    <pre>{serviceError}</pre>
                  </details>
                )}
                <div className="buttons">
                  <button
                    className="primary"
                    disabled={service === "checking" || !!busy}
                    onClick={() =>
                      void refreshService(
                        service === "stopped" || service === "disconnected",
                      )
                    }
                  >
                    {service === "stopped" || service === "disconnected" ? (
                      <Play size={16} />
                    ) : (
                      <RefreshCw size={16} />
                    )}
                    {service === "stopped"
                      ? "启动本机服务"
                      : service === "disconnected"
                        ? "建立连接"
                        : service === "checking"
                          ? "正在检查"
                          : "检查服务"}
                  </button>
                  <button
                    className="action"
                    onClick={() => void loadTools()}
                    disabled={!!busy || service !== "ready"}
                  >
                    <ListTree size={16} />
                    {busy === "tools" ? "正在读取" : "读取工具目录"}
                  </button>
                </div>
              </section>
              {message && <Notice message={message} />}
              {tools && (
                <section className="panel tool-panel">
                  <div className="panel-heading">
                    <h2>MCP 工具</h2>
                    <span>{tools.length} 项</span>
                  </div>
                  {tools.length ? (
                    tools.map((tool) => (
                      <details key={tool.name}>
                        <summary>{tool.name}</summary>
                        {tool.description && <p>{tool.description}</p>}
                        {!!tool.inputSchema && (
                          <pre>{JSON.stringify(tool.inputSchema, null, 2)}</pre>
                        )}
                      </details>
                    ))
                  ) : (
                    <p>服务没有向 Studio 开放工具。</p>
                  )}
                </section>
              )}
            </>
          )}
          {notionOpened && (
            <div hidden={page !== "notion"}>
              <NotionPage active={page === "notion"} />
            </div>
          )}
          {page === "desktop" && <DesktopPage />}
          {remoteOpened && (
            <div hidden={page !== "remote"}>
              <RemotePage active={page === "remote"} />
            </div>
          )}
          {page === "pad" && <WindowsAutomationPage />}
          {discoveryOpened && (
            <div hidden={page !== "discovery"}>
              <DiscoveryPage />
            </div>
          )}
          {releaseOpened && (
            <div hidden={page !== "release"}>
              <ReleasePage />
            </div>
          )}
          {toolsOpened && (
            <div hidden={page !== "tools"}>
              <ToolCenter openEnvironment={() => go("environment")} />
            </div>
          )}
          {environmentOpened && (
            <div hidden={page !== "environment"}>
              <EnvironmentPage openDiagnostics={() => go("diagnostics")} />
            </div>
          )}
          {diagnosticsOpened && (
            <div hidden={page !== "diagnostics"}>
              <DiagnosticsPage openEnvironment={() => go("environment")} />
            </div>
          )}
          {page === "guide" && (
            <>
              <header className="page-head">
                <div>
                  <h1>使用说明</h1>
                  <p>从选择 AI 客户端到验证连接。</p>
                </div>
              </header>
              <section className="panel help-panel">
                <h2>把 AgentOS MCP 接进去</h2>
                <ol>
                  <li>
                    <strong>选择 AI 客户端</strong>
                    <p>
                      打开「AI 客户端」，选择你使用的 Codex、DeepSeek Harness 或
                      Claude Code。
                    </p>
                  </li>
                  <li>
                    <strong>预览并保存配置</strong>
                    <p>
                      选择写入位置，确认屏幕上显示的配置文件。Codex 和 Claude
                      Code 支持写入当前用户配置。DeepSeek Harness
                      可保存试点补丁，用在已安装 MCP 客户端插件的 Profile。
                    </p>
                  </li>
                  <li>
                    <strong>测试连接，刷新客户端</strong>
                    <p>
                      点击「测试连接」检查服务是否响应。保存后，在目标客户端刷新
                      MCP 工具列表，或重新打开客户端。工具列表里应能找到
                      agentos。
                    </p>
                  </li>
                </ol>
                <button className="primary" onClick={() => go("clients")}>
                  去配置客户端 <ArrowRight size={17} />
                </button>
              </section>
              <section className="panel help-panel">
                <h2>连接有问题？</h2>
                <details>
                  <summary>如何让 Codex 使用另一台 Linux 设备？</summary>
                  <p>
                    先在终端核对目标机器的 SSH 主机指纹。添加已部署 AgentOS 的设备，
                    检查连接，再验证远程 MCP。展开通过验证的服务，复制配置到 Codex
                    的 config.toml。自动连接需要可用的 SSH 密钥或本机加密凭据。
                  </p>
                  <button className="link-button" onClick={() => go("remote")}>
                    管理远程设备 <ArrowRight size={16} />
                  </button>
                </details>
                <details>
                  <summary>服务未启动</summary>
                  <p>
                    打开「AgentOS MCP」，点击「启动本机服务」或「建立连接」。
                  </p>
                </details>
                <details>
                  <summary>检查运行环境</summary>
                  <p>
                    打开「环境与组件」，选择你的用途并运行检查。页面会显示缺失的组件和可执行的安装计划。
                  </p>
                </details>
                <details>
                  <summary>连接正常，业务结果仍然待核验</summary>
                  <p>
                    打开「工具管理」，选择工具，分别查看连接、MCP 实调和业务实测的结果。
                    如果只核验了部分数据，请根据检查详情核对其余记录。结果未知时，先核对原请求的回执，避免重复提交。
                  </p>
                </details>
                <details>
                  <summary>如何使用 Notion 或内置技能？</summary>
                  <p>
                    打开「Notion 技能库」，验证连接后同步技能。先预览正文，再决定是否允许本机 MCP 读取。
                    切换到「内置技能」可直接查看并导出 SKILL.md，无需连接 Notion。
                  </p>
                </details>
                <details>
                  <summary>怎样了解新系统支持哪些操作？</summary>
                  <p>在「系统发现」导入 OpenAPI JSON，核对参数、鉴权和写入风险。导入不会调用列出的业务接口。切到「MCP 工具」可测试随包工具，或在隔离实例验证合成业务流程。</p>
                  <p>已有业务工具包时，切到「业务工具包」，选择本机 JSON 文件。页面观察生成的包无需接口文档，可查看控件操作步数和证据摘要。确认地址、入参和写入风险后，可复制 MCP 启动配置。</p>
                </details>
                <details>
                  <summary>怎样更新或回退 Studio？</summary>
                  <p>在「版本更新」检查稳定版。新版安装在独立目录，当前窗口会保留。可以重新打开原来的程序，也可以启动更新器已验证的上一版。</p>
                </details>
                <details>
                  <summary>想撤回刚才的修改</summary>
                  <p>
                    回到对应客户端和写入位置，点击「恢复上一份」。如果客户端已经再次修改了
                    AgentOS 条目，请先核对差异。
                  </p>
                </details>
              </section>
            </>
          )}
        </main>
      </div>
      {confirm && activeProfile && (
        <Confirm
          mode={confirm}
          path={activeProfile.path}
          onClose={() => setConfirm(null)}
          onAccept={() => void apply(confirm)}
        />
      )}
    </div>
  );
}

createRoot(document.getElementById("root")!).render(<App />);
