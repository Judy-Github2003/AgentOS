import { invoke } from "@tauri-apps/api/core";
import {
  Calculator, ChevronRight, Code2, FileText, Globe, Layers, Network, Pencil, Plus,
  RefreshCw, Server, ShieldCheck, Trash2,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { ConfirmAction, CopyAction, Feedback } from "./studio-pages";
import "./remote.css";

const services = [
  { key: "workspaces", installed: "workspaces", label: "工作空间", icon: Layers },
  { key: "openapi", installed: "openapi", label: "接口发现", icon: Code2 },
  { key: "calculator", installed: "desktop", label: "计算器", icon: Calculator },
  { key: "editor", installed: "editor", label: "文本编辑器", icon: FileText },
] as const;
type Service = typeof services[number]["key"];
type BrowserStatus = { version: string; installed: boolean; configuredOrigins: number };
type Report = {
  id: string;
  checkedAt: string;
  ssh: boolean;
  os?: string;
  kernel?: string;
  arch?: string;
  cpu?: number;
  memoryMiB?: number;
  freeMiB?: number;
  ntp?: string;
  installed?: { openapi: boolean; desktop: boolean; editor: boolean; workspaces?: boolean };
  workspaces?: { version: string; capacity: number; active: number; available: number; browser?: BrowserStatus };
  outcome: "READY" | "PARTIAL" | "VERIFIED" | "FAILED" | "UNKNOWN";
  message: string;
  checks?: Array<{
    service: string;
    version?: string;
    tools: number;
    status: "PASS" | "FAILED" | "UNKNOWN";
    detail: string;
  }>;
};
type Profile = {
  name: string;
  host: string;
  port: number;
  user: string;
  root: string;
};
type Device = Profile & {
  id: string;
  hasCredential: boolean;
  connections: Partial<Record<Service, { command: string; args: string[] }>>;
  last?: Report;
};
type Request =
  | { action: "list" }
  | { action: "save"; node: Profile & { id?: string } }
  | { action: "remove" | "forget"; id: string }
  | { action: "probe" | "verify"; id: string; password?: string; remember?: boolean };
type Reply = { nodes: Device[]; result?: Report };

function outcome(report?: Report) {
  if (!report) return "未检查";
  return {
    READY: "已检查",
    VERIFIED: "验证通过",
    FAILED: "检查失败",
    PARTIAL: "部分通过",
    UNKNOWN: "结果未知",
  }[report.outcome];
}

function capacity(mib?: number) {
  if (mib == null) return "—";
  return mib < 1024 ? mib + " MiB" : (mib / 1024).toFixed(1) + " GiB";
}

function DeviceForm({ device, busy, cancel, save }: {
  device?: Device;
  busy: boolean;
  cancel?: () => void;
  save: (request: Request) => void;
}) {
  const [user, setUser] = useState(device?.user ?? "");
  const [root, setRoot] = useState(device?.root ?? "");
  return (
    <form className="panel rd-form" autoComplete="off" onSubmit={event => {
      event.preventDefault();
      const values = new FormData(event.currentTarget);
      const get = (key: string) => String(values.get(key) ?? "").trim();
      save({ action: "save", node: {
        id: device?.id, name: get("name"), host: get("host"),
        port: Number(get("port")), user: user.trim(), root: root.trim(),
      } });
    }}>
      <div className="service-title">
        <span className="client-icon"><Network size={20} /></span>
        <div>
          <h2>{device ? "编辑设备" : "添加 Linux 设备"}</h2>
          <p>填写已部署 AgentOS 的机器信息。保存后即可检查连接。</p>
        </div>
      </div>
      <fieldset disabled={busy} className="rd-fields">
        <label>设备名称
          <input name="name" defaultValue={device?.name} required />
        </label>
        <label>SSH 用户名
          <input name="user" value={user} onChange={e => setUser(e.target.value)} required />
        </label>
        <label>主机地址
          <input name="host" defaultValue={device?.host} required spellCheck={false} />
        </label>
        <label>SSH 端口
          <input name="port" type="number" min={1} max={65535} defaultValue={device?.port ?? 22} required />
        </label>
        <div className="rd-root">
          <label>远程 AgentOS 目录
            <input name="root" value={root} onChange={e => setRoot(e.target.value)}
              required pattern="/.*" title="请填写以 / 开头的 Linux 绝对路径" spellCheck={false} />
          </label>
          <div className="rd-row">
            <p>远程机器上实际存在的绝对路径。</p>
            <button className="link-button" type="button" disabled={!user.trim()}
              onClick={() => setRoot("/home/" + user.trim() + "/.local/share/agentos/node-046")}>
              填入标准目录
            </button>
          </div>
        </div>
      </fieldset>
      <div className="buttons">
        <button className="primary" disabled={busy}>{busy ? "正在保存…" : "保存设备"}</button>
        {cancel && <button className="action" type="button" disabled={busy} onClick={cancel}>取消</button>}
      </div>
    </form>
  );
}

function WorkspaceGuide({ browser }: { browser: boolean }) {
  return (
    <div className="rd-guide">
      <h3>怎么让多个 AI 分开工作？</h3>
      <p>让每个 AI 单独连接，为每项任务开一个空间，核对结果后关闭。每个空间占一个名额，断开连接也会触发回收。</p>
      <p>每条连接只能管理自己开的空间。各空间共用 SSH 账户的文件权限。</p>
      <details>
        <summary>查看工具和调用顺序</summary>
        <ol>
          <li><code>workspace.status</code> 查看节点容量，<code>workspace.list</code> 列出本连接的空间。</li>
          <li><code>workspace.open</code> 用 <code>profile</code> 选择{browser && "浏览器（browser）、"}接口发现（openapi）、计算器（calculator）或文本编辑器（editor），记下返回的 <code>workspace_id</code>。</li>
          <li>用该编号查询 <code>workspace.tools</code>，再向 <code>workspace.call</code> 传入编号、工具名和参数。</li>
          <li><code>workspace.close</code> 释放用完的空间。</li>
        </ol>
        <p>每次新建和调用都用新的 <code>request_id</code>。同一连接内，原请求号和原参数只取回原回执。结果未知时先读回核对，勿换号重试写入。</p>
      </details>
    </div>
  );
}

function Services({ device }: { device: Device }) {
  const report = device.last;
  return (
    <section className="panel rd-services" aria-label="远程 MCP">
      <div className="rd-heading">
        <h2>远程 MCP</h2>
        <p>{report?.installed?.workspaces && (report.workspaces?.browser ? "使用浏览器或并行处理任务，选「工作空间」。" : "并行处理多个任务时，选「工作空间」。")}展开服务可复制 Codex 配置。</p>
      </div>
      {services.map(({ key, label, installed, icon: Icon }) => {
        const check = report?.checks?.find(c => c.service === key);
        const present = report?.installed?.[installed];
        const connection = device.connections[key];
        if (!connection) return null;
        const spaces = key === "workspaces";
        const version = check?.version ?? (spaces ? report?.workspaces?.version : undefined);
        const config = [
          "[mcp_servers." + JSON.stringify("agentos-" + device.id + "-" + key) + "]",
          "command = " + JSON.stringify(connection.command),
          "args = " + JSON.stringify(connection.args),
        ].join("\n");
        const status = check
          ? { PASS: "验证通过", FAILED: "验证失败", UNKNOWN: "结果未知" }[check.status]
          : "未验证";
        return (
          <details key={key} data-service={key} className="rd-service">
            <summary>
              <span className="rd-icon"><Icon size={17} /></span>
              <span className="rd-name">{label}{version && <small>{version}</small>}</span>
              <span>{present == null ? "未检查" : present ? "已安装" : "未找到"}</span>
              <span>{check && check.tools > 0 ? check.tools + " 个工具" : "工具未确认"}</span>
              <span className={"pill " + (check ? check.status === "PASS" ? "good" : "warn" : "")}>{status}</span>
              <ChevronRight size={15} className="rd-chevron" />
            </summary>
            <div className="rd-config">
              {check?.detail && <p className="rd-detail">{check.detail}</p>}
              {spaces && !present
                ? <p>{present === false
                  ? "此目录下没有可用的工作空间服务。部署 0.4.6 节点后，核对目录并检查连接。其他已安装的服务仍可单独使用。"
                  : "先点「检查连接」，确认这台设备支持多个 AI 同时工作。"}</p>
                : <>
                  <p>将以下内容加入 Codex 的 config.toml，再重新加载 MCP。自动连接需要 SSH 密钥或本机加密凭据。</p>
                  <pre>{config}</pre>
                  <CopyAction text={config} label="复制 Codex 配置" />
                  {spaces && <WorkspaceGuide browser={!!report?.workspaces?.browser?.installed} />}
                </>}
            </div>
          </details>
        );
      })}
    </section>
  );
}

function BrowserSummary({ status }: { status?: BrowserStatus }) {
  if (!status || !["0.4.2", "0.4.6"].includes(status.version) || typeof status.installed !== "boolean"
      || !Number.isSafeInteger(status.configuredOrigins) || status.configuredOrigins < 0) {
    return <p className="rd-warning">浏览器配置未知，请重新检查连接。</p>;
  }
  const n = status.configuredOrigins;
  return (
    <div className="rd-browser">
      <div className="rd-row">
        <strong><Globe size={15} aria-hidden="true" />浏览器工作空间 <small>{status.version}</small></strong>
        <span className={!status.installed || !n ? "rd-warning" : undefined}>
          {status.installed ? "组件已安装" : "组件未安装"} · {n ? "已配置 " + n + " 个来源" : "未配置来源"}
        </span>
      </div>
      <p>{!status.installed ? "请先在节点补齐 Chromium 与 Playwright 依赖。" :
        n ? "仅核对安装和配置，未测试网站访问或登录。" : "尚不能打开网页。请先在节点添加允许访问的来源。"}</p>
      <details>
        <summary>如何配置和使用浏览器？</summary>
        <p>在 Fedora 节点安装目录的 <code>browser/origins.json</code> 中，用 JSON 字符串数组列出允许的来源。每项只填协议、主机名和端口，不填路径、参数或登录信息。新开空间后生效，点「检查连接」更新显示。</p>
        <p>复制下方「工作空间」的 MCP 配置。让 AI 调用 <code>workspace.open</code>，将 <code>profile</code> 设为 <code>browser</code>。每个浏览器占一个名额，关闭后不保留登录状态。</p>
        <p>用 <code>workspace.call</code> 调用 <code>browser.open</code> 打开页面，<code>browser.observe</code> 读取控件。根据控件引用，用 <code>browser.fill</code> 填写、<code>browser.select</code> 选择、<code>browser.invoke</code> 触发操作。完成后重新读取结果。</p>
        {status.version === "0.4.6" && <p>用 <code>browser.learn</code> 保存控件特征。页面更新后，先观察再用 <code>browser.resolve</code> 找回控件。无法唯一识别时停止操作。</p>}
      </details>
    </div>
  );
}

function WorkspaceCapacity({ report }: { report: Report }) {
  if (!report.installed?.workspaces) return null;
  const slots = report.workspaces;
  if (!slots || ![slots.active, slots.available, slots.capacity].every(n => Number.isSafeInteger(n) && n >= 0)
      || !slots.capacity || slots.active + slots.available !== slots.capacity) {
    return <p className="rd-warning">工作空间容量未知。请重新检查连接。</p>;
  }
  const full = slots.available === 0;
  return (
    <div className="rd-capacity" data-full={full}>
      <div className="rd-row">
        <strong>工作空间</strong>
        <span>已占用 {slots.active} / {slots.capacity} · <b>{full ? "已满" : "可用 " + slots.available}</b></span>
      </div>
      <meter aria-label="已占用的工作空间" min={0} max={slots.capacity} value={slots.active} />
      <p>{full && "请先关闭用完的空间。"}仅统计本节点的工作空间，点「检查连接」更新。</p>
      {["0.4.2", "0.4.6"].includes(slots.version) ? <BrowserSummary status={slots.browser} /> :
        <p>浏览器工作空间需要 0.4.2 或 0.4.6 节点。当前版本可继续使用原有工具。</p>}
    </div>
  );
}

function Snapshot({ report: r }: { report: Report }) {
  const time = new Date(r.checkedAt);
  const advice = r.outcome === "UNKNOWN" || r.checks?.some(c => c.status === "UNKNOWN")
    ? "未能确认结果。请先核对原会话，系统不会自动重复执行操作。"
    : !r.ssh ? "请检查主机地址、端口和登录方式，在终端核对 SSH 主机指纹。"
    : r.installed && (!r.installed.openapi || !r.installed.desktop || !r.installed.editor)
      ? "请核对远程目录及文件执行权限，并补齐缺失的组件。"
    : r.checks?.some(c => c.status === "FAILED") ? "请展开对应服务，核对未通过的项目。" : "";
  return (
    <div className="rd-snapshot" aria-live="polite">
      <div className="rd-row">
        <h3>上次检查</h3>
        <time dateTime={r.checkedAt}>{Number.isNaN(+time) ? "时间未知" : time.toLocaleString("zh-CN", { hour12: false })}</time>
      </div>
      <p>{r.message}</p>
      {advice && <p className="rd-warning">{advice}</p>}
      {r.ssh && <>
        <dl className="connection-summary">
          <div><dt>处理器</dt><dd>{r.cpu != null ? r.cpu + " 逻辑核" : "—"}</dd></div>
          <div><dt>内存</dt><dd>{capacity(r.memoryMiB)}</dd></div>
          <div><dt>可用磁盘</dt><dd>{capacity(r.freeMiB)}</dd></div>
        </dl>
        <p>{[r.os, r.arch, r.kernel].filter(Boolean).join(" · ")}</p>
        {r.ntp === "no" && <p className="rd-warning">设备时钟未同步，跨机器核对时请使用会话号。</p>}
        <WorkspaceCapacity report={r} />
      </>}
    </div>
  );
}

function DevicePanel({ device, busy, active, edit, request }: {
  device: Device;
  busy: string;
  active: boolean;
  edit: () => void;
  request: (action: Request) => void;
}) {
  const [confirm, setConfirm] = useState<"remove" | "forget" | null>(null);
  const password = useRef<HTMLInputElement>(null);
  const remember = useRef<HTMLInputElement>(null);
  const [auth, setAuth] = useState(false);
  function clear() {
    if (password.current) password.current.value = "";
    if (remember.current) remember.current.checked = false;
    setAuth(false);
  }
  useEffect(() => { if (!active) clear(); }, [active]);
  function run(action: "probe" | "verify") {
    const secret = password.current?.value;
    const save = remember.current?.checked;
    clear();
    request({ action, id: device.id, ...(secret ? { password: secret, remember: save } : {}) });
  }
  const report = device.last;
  return (
    <div className="rd-detail-pane">
      <section className="panel">
        <div className="profile-head">
          <span className="client-icon"><Server size={19} /></span>
          <div>
            <h2>{device.name}</h2>
            <p>{device.user}@{device.host} · 端口 {device.port}</p>
          </div>
          <button className="icon-button" onClick={edit} disabled={!!busy} aria-label="编辑设备" title="编辑设备"><Pencil size={16} /></button>
          <button className="icon-button rd-danger" onClick={() => setConfirm("remove")} disabled={!!busy} aria-label="移除设备" title="移除设备"><Trash2 size={16} /></button>
        </div>
        <div className="profile-body">
          <div className="rd-row rd-location">
            <code>{device.root}</code>
            <span className={"pill " + (!report ? "" : report.ssh ? "good" : "warn")}>
              <i />{!report ? "SSH 未检查" : report.ssh ? "SSH 已连通" : "SSH 未连通"}
            </span>
          </div>
          <div className="rd-row rd-auth">
            <input type="password" ref={password} aria-label="SSH 密码" autoComplete="off"
              placeholder={device.hasCredential ? "已保存凭据，可留空" : "SSH 密码，使用密钥时留空"}
              disabled={!!busy} onChange={e => setAuth(!!e.target.value)}
              onKeyDown={e => { if (e.key === "Enter" && !e.nativeEvent.isComposing && !busy) run("probe"); }} />
            <label><input type="checkbox" ref={remember} disabled={!auth || !!busy} />在本机加密保存</label>
            {device.hasCredential && <button className="link-button" disabled={!!busy}
              onClick={() => setConfirm("forget")}>清除凭据</button>}
          </div>
          <div className="buttons">
            <button className="action" disabled={!!busy} onClick={() => run("probe")}>
              <RefreshCw size={15} />{busy === "probe" ? "正在检查…" : "检查连接"}
            </button>
            <button className="primary" disabled={!!busy} onClick={() => run("verify")}>
              <ShieldCheck size={16} />{busy === "verify" ? "正在验证…" : "验证远程 MCP"}
            </button>
          </div>
          <p className="rd-hint">检查连接只读取设备信息和工作空间容量。验证还会解析接口文档，在独立桌面操作计算器、输入和读回文本，不保存文档。</p>
          {report && <Snapshot report={report} />}
        </div>
      </section>
      <Services device={device} />
      {confirm && <ConfirmAction
        title={confirm === "remove" ? "移除这台设备？" : "清除本机凭据？"}
        description={confirm === "remove"
          ? "将从本机列表移除「" + device.name + "」。远程文件和手动添加的 Codex 配置会保留。"
          : "清除「" + device.name + "」的本机加密凭据。后续自动连接需要可用的 SSH 密钥或重新保存凭据。"}
        accept={confirm === "remove" ? "确认移除" : "确认清除"}
        close={() => setConfirm(null)}
        run={() => {
          const action = confirm;
          clear();
          setConfirm(null);
          request({ action, id: device.id });
        }}
      />}
    </div>
  );
}

export function RemotePage({ active }: { active: boolean }) {
  const [devices, setDevices] = useState<Device[]>([]);
  const [selected, setSelected] = useState("");
  const [editing, setEditing] = useState<"add" | "edit" | null>(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [loaded, setLoaded] = useState(false);
  const lock = useRef(false);
  const device = devices.find(d => d.id === selected) ?? devices[0];
  function navigate(id: string, mode: typeof editing = null) {
    setSelected(id);
    setEditing(mode);
    setError("");
  }
  async function run(request: Request) {
    if (lock.current) return;
    lock.current = true;
    setBusy(request.action);
    setError("");
    try {
      const { nodes } = await invoke<Reply>("remote_control", { request });
      const next = request.action === "save"
        ? request.node.id ?? nodes.find(n => !devices.some(d => d.id === n.id))?.id
        : selected;
      setDevices(nodes);
      setLoaded(true);
      navigate(nodes.find(n => n.id === next)?.id ?? nodes[0]?.id ?? "");
    } catch (e) {
      let message = typeof e === "string" ? e : "未能读取远程设备信息，请检查本机 AgentOS 组件。";
      if ("password" in request && request.password) message = message.replaceAll(request.password, "•••");
      setError(message);
    } finally {
      lock.current = false;
      setBusy("");
    }
  }
  useEffect(() => { void run({ action: "list" }); }, []);
  const disabled = !!busy || !!editing;
  return (
    <div className="rd-page" aria-busy={!!busy}>
      <header className="page-head">
        <div>
          <h1>远程设备</h1>
          <p>通过 SSH 让 AI 使用局域网内其他 Linux 设备上的工具。</p>
        </div>
        <div className="buttons">
          <button className="icon-button" title="刷新设备列表" aria-label="刷新设备列表"
            disabled={disabled} onClick={() => run({ action: "list" })}><RefreshCw size={16} /></button>
          {device && <button className="action" disabled={disabled}
            onClick={() => navigate(device.id, "add")}><Plus size={16} />添加设备</button>}
        </div>
      </header>
      <Feedback text={error} error />
      {!loaded && busy && <p role="status">正在读取设备列表…</p>}
      {loaded && <div className={device ? "rd-layout" : "rd-first"}>
        {device && <nav className="rd-list" aria-label="已保存设备">
          {devices.map(item => (
            <button key={item.id} className="client-option" disabled={disabled}
              aria-pressed={item.id === device.id && editing !== "add"} onClick={() => navigate(item.id)}>
              <span className="client-label">
                <strong>{item.name}</strong>
                <small>{item.host}</small>
                <small className="rd-outcome" data-state={item.last?.outcome}>{outcome(item.last)}</small>
              </span>
              <ChevronRight className="client-arrow" size={16} />
            </button>
          ))}
        </nav>}
        {!device || editing
          ? <DeviceForm key={editing === "edit" ? device.id : "new"}
              device={editing === "edit" ? device : undefined}
              busy={!!busy} cancel={device ? () => navigate(device.id) : undefined} save={run} />
          : <DevicePanel key={device.id} device={device} busy={busy} active={active}
              edit={() => navigate(device.id, "edit")} request={run} />}
      </div>}
    </div>
  );
}
