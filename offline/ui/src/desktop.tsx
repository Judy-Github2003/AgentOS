import { invoke } from "@tauri-apps/api/core";
import { Crosshair, Monitor, MousePointer2, RefreshCw, Search, Square } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { CopyAction, Feedback } from "./studio-pages";
import "./desktop.css";

type WindowInfo = { id: number; key: string; title: string; app: string };
type Session = { bound: true; id: number; app: string; session: string; allowActions: boolean };
type Status = ({ bound: false } | Session) & { studioPath?: string };
type Control = {
  ref: string;
  label: string;
  role: string;
  action: "toggle" | "select" | "expand" | "invoke" | "guide";
  value: boolean | null;
  enabled: boolean;
  ambiguous: boolean;
};
type Snapshot = Session & { controls: Control[]; truncated: boolean; visited: number };
type Comparison = { version: string; controls: number; complete: boolean; roles: Record<string, number> };
type Receipt = {
  status: "UNKNOWN" | "verified" | "stopped";
  steps?: { dispatched: boolean; outcome: string }[];
  reason?: string;
  replayed?: boolean;
};
type Step = { ref: string; desired: boolean } | { ref: string; expect: string };
const activity = {
  status: "正在检查连接…", list: "正在查找本机窗口…", bind: "正在连接窗口…",
  observe: "正在读取控件…", compare: "正在对照控件…", stop: "正在停止…",
  guide: "蓝框正在指示位置，连按两次 Esc 可停止。", run: "正在执行并核对控件，连按两次 Esc 可停止。",
};
type Job = keyof typeof activity;
const errors: Record<string, string> = {
  unbound: "连接已断开，请刷新连接并重新选择窗口。",
  session_changed: "其他客户端更换了连接，请刷新连接。",
  window_changed: "窗口已关闭、最小化或变化，请还原窗口后刷新连接。",
  window_blocked: "目标窗口暂时不可用。请先处理它的弹窗。",
  stale_ref: "这个控件已变化，请刷新控件再选择。",
  ambiguous: "存在多个相同控件，无法唯一定位。",
  disabled: "应用暂时不允许操作这个控件。",
  incomplete: "控件过多，当前读取不完整，请切换到更简洁的窗口。",
  busy: "另一个任务正在处理此窗口，请稍后刷新。",
  storage: "本机记录无法保存，请检查磁盘空间和目录权限。",
  uia_init: "无法启动 Windows 自动化，请检查当前用户的桌面环境。",
  uia_read: "无法读取控件，请检查应用权限并确认目标窗口可用。",
  read_only: "AI 当前只能查看和指路。",
  invalid_plan: "操作参数不完整，请刷新控件并核对预期变化。",
  precondition: "当前状态不满足操作条件。请刷新控件，确认预期控件还未出现。",
  operation_conflict: "操作编号冲突，先在应用里核对原操作。",
  target_changed: "目标窗口已移动或消失，请刷新后重新定位。",
  target_obscured: "控件被其他窗口遮挡。请把两个窗口并排放好，再点「指给我看」。",
  cancelled: "已停止标注，目标位置或连接可能已变化。",
  interrupted: "操作已中止，请核对目标窗口中的变化。",
  invalid_rect: "无法确定可见位置，请确保控件完整显示。",
  overlay_unavailable: "暂时无法显示标记，请检查桌面环境。",
  sidecar_missing: "找不到 desktop 文件夹里的 agent-desktop.exe，请使用完整安装包。",
  sidecar_hash: "对照工具未通过文件校验，已拒绝运行。请恢复原始安装包。",
  sidecar_failed: "对照未完成，请检查目标窗口和临时目录权限。",
  timeout: "窗口没有及时响应，请确认应用可用后刷新。",
  UNKNOWN: "结果未知（UNKNOWN）。操作可能已生效，请先在应用里核对，系统不会自动重试。",
};
function explain(code: unknown) {
  return typeof code === "string" && Object.hasOwn(errors, code)
    ? errors[code] : "未能完成请求，请核对目标窗口并刷新连接。";
}
function desktop<T>(action: Job, args: object = {}) {
  return invoke<T>("desktop_center", { action, args });
}
function stateOf(c: Control) {
  if (c.ambiguous) return "同名";
  if (!c.enabled) return "已禁用";
  if (c.action === "guide") return "仅指路";
  if (c.action === "invoke") return "";
  if (c.value == null) return "状态未知";
  if (c.action === "toggle") return c.value ? "已勾选" : "未勾选";
  if (c.action === "expand") return c.value ? "已展开" : "已收起";
  return c.value ? "已选中" : "未选中";
}
function verb(c: Control) {
  if (!c.enabled || c.ambiguous) return "";
  if (c.action === "invoke") return "点击";
  if (c.action === "select") return c.value === false ? "选中" : "";
  if (c.value == null) return "";
  if (c.action === "toggle") return c.value ? "取消勾选" : "勾选";
  if (c.action === "expand") return c.value ? "收起" : "展开";
  return "";
}
function receiptMessage(result: Receipt) {
  const step = result.steps?.[0];
  if (result.status === "UNKNOWN" || step?.outcome === "UNKNOWN") return errors.UNKNOWN;
  if (result.status === "stopped") return explain(result.reason || "interrupted");
  if (result.status !== "verified") return errors.UNKNOWN;
  if (step?.outcome === "already_set") return "控件已是目标状态，未重复操作。";
  if (step?.outcome !== "control_verified") return errors.UNKNOWN;
  return (result.replayed ? "已读取原操作记录。" : "") + "控件变化已核验。业务结果需在目标应用中另行确认。";
}

const roles: Record<string, string> = {
  button: "按钮", checkbox: "复选框", combobox: "组合框", group: "分组", link: "链接",
  list: "列表", listitem: "列表项", menu: "菜单", menuitem: "菜单项", radio: "单选项",
  radiobutton: "单选按钮", slider: "滑块", switch: "开关", tab: "标签栏", tabitem: "选项卡",
  textfield: "文本框", treeitem: "树节点", window: "窗口", other: "其他",
};
function Compare({ result, busy, onCompare }: {
  result: Comparison | null; busy: boolean; onCompare: () => void;
}) {
  return <details className="da-details">
    <summary>控件没找全？使用另一个工具对照</summary>
    <p>agent-desktop 会在本机临时目录短暂处理窗口中的控件文字和字段内容。请先关闭敏感内容。这里只展示类型和数量。</p>
    <button className="action" disabled={busy} onClick={onCompare}>开始只读对照</button>
    {result && <div className="da-comparison" role="status">
      <strong>agent-desktop {result.version} · {result.controls} 个控件 · {result.complete ? "读取完成" : "仅部分可读"}</strong>
      <p>{Object.entries(result.roles).map(([role, count]) => (roles[role] || "其他") + " " + count).join("　")}</p>
      <p>两种工具识别的控件类型不同，数量仅供参考。</p>
    </div>}
  </details>;
}

function Controls({ view, busy, guide, run }: {
  view: Snapshot; busy: boolean; guide: (c: Control) => void; run: (c: Control, step: Step) => void;
}) {
  const [query, setQuery] = useState("");
  const [selected, setChoice] = useState<Control | null>(null);
  const choice = selected && view.controls.includes(selected) ? selected : null;
  const [expect, setExpect] = useState("");
  const visible = view.controls.filter(c => (c.label + " " + c.role).toLowerCase().includes(query.trim().toLowerCase()));
  const word = choice && verb(choice);
  const next = expect.trim();
  const expectedPresent = view.controls.some(c => c.label === next);
  const tooLong = new Blob([next]).size > 180;
  const invalid = !next || expectedPresent || tooLong || /[\u0000-\u001f\u007f-\u009f]/.test(next);
  const canAct = !!choice && !!word && !busy && !view.truncated && !choice.ambiguous
    && (choice.action !== "invoke" || !invalid);
  function execute() {
    if (!canAct || !choice) return;
    run(choice, choice.action === "invoke" ? { ref: choice.ref, expect: next }
      : { ref: choice.ref, desired: choice.action === "select" || !choice.value });
  }
  return <section className="panel da-card" aria-label="窗口控件">
    <div className="panel-heading">
      <h2>选择控件 <span className="da-count">{view.controls.length}</span></h2>
      <label className="da-filter">
        <Search size={15} />
        <input type="search" aria-label="搜索控件" placeholder="按名称或类型查找" value={query} disabled={busy}
          onChange={e => { setQuery(e.target.value); setChoice(null); setExpect(""); }} />
      </label>
    </div>
    {view.truncated && <Feedback error text="只读取了部分控件，已暂停指路和操作。请缩小范围后刷新。" />}
    {visible.length ? <div className="da-workspace">
      <div className="da-items" role="group" aria-label="可见控件">
        {visible.map((c,i) => <button key={c.ref + i} aria-pressed={c === choice}
          disabled={busy || view.truncated || c.ambiguous} onClick={() => { setChoice(c); setExpect(""); }}>
          <span><strong>{c.label}</strong><small>{c.role}</small></span>
          <small>{stateOf(c)}</small>
        </button>)}
      </div>
      <div className="da-action">
        {choice && !view.truncated ? <>
          <h3>{choice.label}</h3>
          <p>{[choice.role, stateOf(choice)].filter(Boolean).join(" · ")}</p>
          <button className="action" disabled={busy || choice.ambiguous} onClick={() => guide(choice)}>
            <Crosshair size={16} />指给我看
          </button>
          <p>请先露出目标控件，蓝框会短暂标记它的位置。</p>
          {word ? <div className="da-execute">
            <h3>帮我操作</h3>
            {choice.action === "invoke" && <>
              <label>点击后应新出现的控件名称
                <input aria-label="预期控件名称" autoComplete="off" spellCheck={false} value={expect} disabled={busy}
                  onChange={e => setExpect(e.target.value)} maxLength={180} />
              </label>
              <p>{expectedPresent ? "这个名称已经存在，无法据此核验。" : tooLong ? "名称过长，请缩短。"
                : "请填写准确名称。点击可能提交或删除数据，请先确认按钮用途。"}</p>
            </>}
            <button className="primary" disabled={!canAct} onClick={execute}><MousePointer2 size={16}/>
              <span>{word}「{choice.label}」</span>
            </button>
          </div> : <p>当前状态下仅支持指路。</p>}
        </> : <>
          <Crosshair size={23} />
          <h3>{view.truncated ? "读取不完整" : "想找哪个控件？"}</h3>
          <p>选中控件后，可以指给你看，也可以按你指定的方式帮你操作。同名且类型相同的控件无法区分，已禁用。</p>
        </>}
      </div>
    </div> : <p className="da-empty">{query.trim() ? "没有匹配的控件。请换个名称查找。" : "暂未读到可用控件。请确认窗口已展开并加载完毕，也可以使用下方的只读对照。"}</p>}
  </section>;
}

export function DesktopPage() {
  const [path, setPath] = useState("");
  const [link, setLink] = useState<Session | null>(null);
  const [targets, setTargets] = useState<WindowInfo[]>([]);
  const [key, setKey] = useState("");
  const [allow, setAllow] = useState(false);
  const [view, setView] = useState<Snapshot | null>(null);
  const [comparison, setComparison] = useState<Comparison | null>(null);
  const [busy, setBusy] = useState<Job | null>(null);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const ticket = useRef(0);
  const current = useRef<Job | null>(null);
  const selected = targets.find(t => t.key === key);

  // Stopping supersedes pending work. A late reply must never restore an old scope.
  async function task(job: Job, work: (active: () => boolean) => Promise<void>) {
    if (current.current && (job !== "stop" || current.current === "stop")) return;
    const id = ++ticket.current;
    const active = () => id === ticket.current;
    current.current = job;
    setBusy(job);
    setError("");
    setMessage("");
    try { await work(active); }
    catch (e) {
      if (!active()) return;
      if (job === "run" || ["session_changed", "unbound", "window_changed", "stale_ref"].includes(String(e))) {
        setView(null);
        setComparison(null);
      }
      setError(job === "run" && (typeof e !== "string" || !Object.hasOwn(errors, e)) ? errors.UNKNOWN : explain(e));
    } finally {
      if (active()) { current.current = null; setBusy(null); }
    }
  }

  async function observe(scope: Session, active: () => boolean) {
    setView(null);
    setComparison(null);
    const snapshot = await desktop<Snapshot>("observe", { session: scope.session });
    if (!active()) return;
    if (snapshot.session !== scope.session) throw "session_changed";
    setView(snapshot);
  }
  function refresh() {
    void task("status", async active => {
      setView(null); setComparison(null); setTargets([]); setKey(""); setAllow(false);
      const status = await desktop<Status>("status");
      if (!active()) return;
      setPath(status.studioPath || "");
      setLink(status.bound ? status : null);
      if (status.bound) await observe(status, active);
      else {
        const result = await desktop<{ windows: WindowInfo[] }>("list");
        if (active()) setTargets(result.windows);
      }
    });
  }
  useEffect(() => {
    refresh();
    return () => { ticket.current++; current.current = null; };
  }, []);

  function bind() {
    if (!selected) return;
    void task("bind", async active => {
      const scope = await desktop<Session>("bind", { id: selected.id, key: selected.key, allowActions: allow });
      if (!active()) return;
      setLink(scope);
      setTargets([selected]);
      await observe(scope, active);
    });
  }
  function stop() {
    if (!link) return;
    const pending = current.current === "run";
    void task("stop", async active => {
      setView(null); setComparison(null);
      await desktop("stop", { session: link.session });
      if (!active()) return;
      setLink(null); setTargets([]); setKey(""); setAllow(false);
      if (pending) setError("已断开。已发出的操作可能生效，请先在应用中核对，系统不会自动重试。");
      else setMessage("已停止并断开。");
      const result = await desktop<{ windows: WindowInfo[] }>("list");
      if (active()) setTargets(result.windows);
    });
  }
  function run(c: Control, step: Step) {
    if (!link || !view || view.truncated || c.ambiguous || !c.enabled) return;
    void task("run", async active => {
      const result = await desktop<Receipt>("run", {
        session: link.session, operation: crypto.randomUUID(), steps: [step],
      });
      if (!active()) return;
      setView(null); setComparison(null);
      const summary = receiptMessage(result);
      if (result.status !== "verified" || summary === errors.UNKNOWN) {
        setError(summary);
        return;
      }
      setMessage(c.label + " · " + summary);
      await observe(link, active);
    });
  }
  function guide(c: Control) {
    if (!link || !view || view.truncated || c.ambiguous) return;
    void task("guide", async active => {
      await desktop("guide", { session: link.session, ref: c.ref });
      if (active()) setMessage("已标记「" + c.label + "」的位置，未改变控件状态。");
    });
  }
  function compare() {
    if (!link) return;
    void task("compare", async active => {
      setComparison(null);
      const result = await desktop<Comparison>("compare", { session: link.session });
      if (active()) setComparison(result);
    });
  }
  const config = JSON.stringify({ mcpServers: { "agentos-desktop": { command: path, args: ["--desktop-mcp"] } } }, null, 2);
  return <div className="desktop-page">
    <header className="page-head">
      <div><h1>桌面助手</h1><p>连接一个 Windows 窗口，找到控件，再决定怎么操作。</p></div>
      <button className="action" disabled={!!busy} onClick={refresh}><RefreshCw size={16}/>{link ? "刷新连接" : "刷新窗口"}</button>
    </header>
    <section className="panel da-card" aria-label="窗口连接">
      {link ? <>
        <div className="panel-heading">
          <div className="da-window"><Monitor size={20}/><div>
            <h2>{selected?.id === link.id ? selected.title : link.app}</h2>
            <p>{link.app} · 窗口 {link.id} · {link.allowActions ? "已允许 AI 操作" : "AI 仅可查看和指路"}</p>
          </div></div>
          <div className="buttons">
            <button className="action" disabled={!!busy} onClick={() => task("observe", active => observe(link, active))}>
              <RefreshCw size={15}/>刷新控件
            </button>
            <button className="action da-stop" disabled={busy === "stop"} onClick={stop}>
              <Square size={14}/>停止并断开
            </button>
          </div>
        </div>
        <p className="da-hint">连按两次 Esc 可中止当前动作。停止并断开会解除 AI 访问，已发出的操作无法撤回。</p>
      </> : <>
        <h2>选择窗口</h2>
        <div className="da-pick">
          <select aria-label="选择窗口" disabled={!!busy || !targets.length} value={key}
            onChange={e => { setKey(e.target.value); setAllow(false); }}>
            <option value="">{busy ? "正在读取…" : targets.length ? "请选择要连接的窗口" : "请打开目标应用并刷新窗口"}</option>
            {targets.map(t => <option key={t.key} value={t.key}>{t.title} · {t.app} · {t.id}</option>)}
          </select>
          <button className="primary" disabled={!selected || !!busy} onClick={bind}>连接窗口</button>
        </div>
        <label className="da-permission"><input type="checkbox" checked={allow} disabled={!!busy || !selected}
          onChange={e => setAllow(e.target.checked)}/>允许 AI 直接操作此窗口</label>
        <p>{allow ? "已接入的 AI 可直接触发控件，包括提交和删除。请确认窗口内的内容适合交给 AI 操作。"
          : "默认只允许接入的 AI 读取控件名称、状态和指路。你仍可在本页手动执行。"}</p>
      </>}
    </section>
    {busy && <p role="status" className="da-busy">{activity[busy]}</p>}
    <Feedback error text={error} />
    <Feedback text={message} />
    {view && link && <Controls key={link.session} view={view} busy={!!busy} guide={guide} run={run}/>}
    {(path || link) && <section className="panel da-card" aria-label="桌面助手设置">
      {path && <details className="da-details">
        <summary>接入 AI 客户端</summary>
        <p>将以下配置合并到客户端的 mcpServers 中。桌面助手仅开放已连接的窗口。切换页面不会断开连接。</p>
        <pre>{config}</pre>
        <CopyAction label="复制 MCP 配置" text={config}/>
      </details>}
      {link && <Compare result={comparison} busy={!!busy} onCompare={compare}/>}
    </section>}
  </div>;
}
