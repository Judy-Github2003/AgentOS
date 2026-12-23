import { invoke } from "@tauri-apps/api/core";
import { ArrowDown, ArrowUp, Check, Crosshair, Eye, FolderOpen, ListOrdered, Monitor, MousePointer2, Pause, Play, Plus, RefreshCw, Save, Search, Square, Trash2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { CopyAction, Feedback } from "./studio-pages";
import "./desktop.css";
import {LivePanel} from "./live";

type WindowInfo = { id: number; key: string; title: string; app: string };
type Session = { bound: true; id: number; app: string; session: string; allowActions: boolean };
type Status = ({ bound: false } | Session) & { studioPath?: string };
type Control = {
  ref: string;
  label: string;
  role: string;
  action: "toggle" | "select" | "expand" | "invoke" | "guide" | "fill";
  value: boolean | null;
  enabled: boolean;
  ambiguous: boolean;
};
type Snapshot = Session & { controls: Control[]; truncated: boolean; visited: number; scan?: Record<string, number> };
type Comparison = { version: string; controls: number; complete: boolean; roles: Record<string, number> };
type Receipt = {
  status: "UNKNOWN" | "verified" | "stopped";
  steps?: { dispatched: boolean; outcome: string }[];
  reason?: string;
  replayed?: boolean;
};
type Step = { ref: string; desired: boolean } | { ref: string; expect: string } | { ref: string; text: string };
type Preview = {
  ready: boolean; effect: "controls" | "invoke";
  steps: (Pick<Control, "label" | "role" | "action" | "value"> & { desired?: boolean; expect?: string; skip: boolean; textLength?: number })[];
};
type Progress = {
  active: boolean; stage: "idle" | "running" | "checking" | "paused" | "verified" | "stopped" | "UNKNOWN";
  index: number; total: number; operation: string; reason?: string;
};
type Recipe = { id: string; name: string; count: number };
type Draft = { steps: Step[]; preview?: Preview; name?: string };
const empty: Draft = { steps: [] };
type LiveAction = "progress" | "pause" | "resume" | "recipes";
const activity = {
  status: "正在检查连接…", list: "正在查找本机窗口…", bind: "正在连接窗口…",
  observe: "正在读取控件…", compare: "正在对照控件…", stop: "正在停止…",
  preview: "正在检查每步的目标和条件…", save: "正在保存到本机…", resolve: "正在重新定位控件…", forget: "正在移除本地流程…",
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
  stale_recipe: "这个流程和当前窗口不匹配。请核对应用和页面后重新载入。",
  recipe_not_found: "流程已不存在，请刷新连接。",
  not_running: "任务已结束，无法再控制它。",
  invalid_name: "请填写简短的流程名称，不要包含特殊符号。",
  invalid_text: "请填写 1 至 256 个字符的单行普通文本。",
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
function desktop<T>(action: Job | LiveAction, args: object = {}) {
  return invoke<T>("desktop_center", { action, args });
}
function stateOf(c: Control) {
  if (c.ambiguous) return "同名";
  if (!c.enabled) return "已禁用";
  if (c.action === "guide") return "仅指路";
  if (c.action === "invoke") return "";
  if (c.action === "fill") return "可填写";
  if (c.value == null) return "状态未知";
  if (c.action === "toggle") return c.value ? "已勾选" : "未勾选";
  if (c.action === "expand") return c.value ? "已展开" : "已收起";
  return c.value ? "已选中" : "未选中";
}
function verb(c: Control) {
  if (!c.enabled || c.ambiguous) return "";
  if (c.action === "invoke") return "点击";
  if (c.action === "fill") return "填写";
  if (c.action === "select") return c.value === false ? "选中" : "";
  if (c.value == null) return "";
  if (c.action === "toggle") return c.value ? "取消勾选" : "勾选";
  if (c.action === "expand") return c.value ? "收起" : "展开";
  return "";
}
function receiptMessage(result: Receipt, count: number) {
  if (result.status === "UNKNOWN" || result.steps?.some(s => s.outcome === "UNKNOWN")) return errors.UNKNOWN;
  if (result.status === "stopped") return explain(result.reason || "interrupted");
  if (result.status !== "verified" || result.steps?.length !== count ||
    result.steps.some(s => !["already_set", "control_verified"].includes(s.outcome))) return errors.UNKNOWN;
  const skip = result.steps.filter(s => s.outcome === "already_set").length;
  if (skip === count) return "控件已是目标状态，未重复操作。";
  return (result.replayed ? "已读取原操作记录。" : "") + (count > 1 ? "已核验 " + (count - skip) + " 步，跳过 " + skip + " 步。" : "控件变化已核验。") +
    "业务结果需在目标应用中另行确认。";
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
    <p>agent-desktop 会在本机临时目录短暂处理窗口中的控件文字和字段内容。这里只展示类型和数量。</p>
    <button className="action" disabled={busy} onClick={onCompare}>开始只读对照</button>
    {result && <div className="da-comparison" role="status">
      <strong>agent-desktop {result.version} · {result.controls} 个控件 · {result.complete ? "读取完成" : "仅部分可读"}</strong>
      <p>{Object.entries(result.roles).map(([role, count]) => (roles[role] || "其他") + " " + count).join("　")}</p>
      <p>两种工具识别的控件类型不同，数量仅供参考。</p>
    </div>}
  </details>;
}

function Controls({ view, locked, draft, add, guide, run }: {
  view: Snapshot; locked: boolean; draft: Draft; add: (step: Step) => void;
  guide: (c: Control) => void; run: (steps: Step[], title: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [selected, setChoice] = useState<Control | null>(null);
  const [input, setInput] = useState("");
  const choice = selected && view.controls.includes(selected) ? selected : null;
  const visible = view.controls.filter(c => (c.label + " " + c.role).toLowerCase().includes(query.trim().toLowerCase()));
  const word = choice && verb(choice);
  const next = input.trim();
  const expectedPresent = view.controls.some(c => c.label === next);
  const tooLong = new Blob([next]).size > 180;
  const invalid = /[\u0000-\u001f\u007f-\u009f]/.test(input);
  const canAct = !!word && !!choice && !locked && !view.truncated && !choice.ambiguous
    && (choice.action !== "invoke" || (!invalid && !!next && !expectedPresent && !tooLong))
    && (choice.action !== "fill" || (!invalid && !!next && [...input].length <= 256));
  function act(queue: boolean) {
    if (!canAct || !choice) return;
    const step = choice.action === "invoke" ? { ref: choice.ref, expect: next }
      : choice.action === "fill" ? { ref: choice.ref, text: input }
      : { ref: choice.ref, desired: choice.action === "select" || !choice.value };
    setInput("");
    if (queue) add(step);
    else run([step], choice.label);
  }
  const maxSteps = draft.steps.length >= 8;
  const alreadyQueued = draft.steps.some(s => s.ref === choice?.ref);
  return <section className="panel da-card" aria-label="窗口控件">
    <div className="panel-heading">
      <h2>选择控件 <span className="da-count">{view.controls.length}</span></h2>
      <label className="da-filter">
        <Search size={15} />
        <input type="search" aria-label="搜索控件" placeholder="按名称或类型查找" value={query} disabled={locked}
          onChange={e => { setQuery(e.target.value); setChoice(null); setInput(""); }} />
      </label>
    </div>
    {view.scan && !view.controls.length && <div className="da-coverage">
      <strong>应用返回了 {view.visited} 个界面节点</strong>
      <p>{Object.entries({
        offscreen:"屏幕外", other_process:"其他进程", other_type:"非交互元素", no_bounds:"没有可见范围",
        outside:"窗口内容区以外", no_runtime_id:"没有定位标识", unreadable:"状态未读到"
      }).filter(([k])=>view.scan?.[k]).map(([k,label])=>label+" "+view.scan?.[k]).join(" · ") || "没找到可直接操作的控件"}</p>
    </div>}
    {view.truncated && <Feedback error text="只读取了部分控件，已暂停指路和操作。请缩小范围后刷新。" />}
    {visible.length ? <div className="da-workspace">
      <div className="da-items" role="group" aria-label="可见控件">
        {visible.map((c,i) => <button key={c.ref + i} aria-pressed={c === choice}
          disabled={locked || view.truncated || c.ambiguous} onClick={() => { setChoice(c); setInput(""); }}>
          <span><strong>{c.label}</strong><small>{c.role}</small></span>
          <small>{draft.steps.some(s => s.ref === c.ref) ? "已添加" : stateOf(c)}</small>
        </button>)}
      </div>
      <div className="da-action">
        {choice && !view.truncated ? <>
          <h3>{choice.label}</h3>
          <p>{[choice.role, stateOf(choice)].filter(Boolean).join(" · ")}</p>
          <button className="action" disabled={locked || choice.ambiguous} onClick={() => guide(choice)}>
            <Crosshair size={16} />指给我看
          </button>
          <p>请先露出目标控件，蓝框会短暂标记它的位置。</p>
          {word ? <div className="da-execute">
            <h3>帮我操作</h3>
            {choice.action === "invoke" && <>
              <label>点击后应新出现的控件名称
                <input aria-label="预期控件名称" autoComplete="off" spellCheck={false} value={input} disabled={locked}
                  onChange={e => setInput(e.target.value)} maxLength={180} />
              </label>
              <p>{expectedPresent ? "这个名称已经存在，无法据此核验。" : tooLong ? "名称过长，请缩短。"
                : "请填写准确名称。点击可能提交或删除数据，请先确认按钮用途。"}</p>
            </>}
            {choice.action === "fill" && <>
              <label>要填写的普通文本
                <input aria-label="要填写的普通文本" autoComplete="off" autoCorrect="off" spellCheck={false} value={input} disabled={locked}
                  onChange={e => setInput(e.target.value)} maxLength={256} />
              </label>
              <p>写入时会替换原有内容。</p>
            </>}
            <div className="da-row">
              {!draft.steps.length && <button className="primary" disabled={!canAct} onClick={() => act(false)}><MousePointer2 size={16}/>
                <span>{word}「{choice.label}」</span>
              </button>}
              <button className={draft.steps.length ? "primary" : "action"} disabled={!canAct || maxSteps || alreadyQueued} onClick={() => act(true)}>
                {alreadyQueued ? <Check size={15}/> : <Plus size={15}/>}{alreadyQueued ? "已加入流程" : maxSteps ? "已满 8 步" : "加入流程"}
              </button>
            </div>
          </div> : <p>当前状态下仅支持指路。</p>}
        </> : <>
          <Crosshair size={23} />
          <h3>{view.truncated ? "读取不完整" : "想找哪个控件？"}</h3>
          <p>先选中控件，再标记位置或执行操作。多步任务可以逐项加入流程。无法区分的同名项已停用。</p>
        </>}
      </div>
    </div> : <p className="da-empty">{query.trim() ? "没有匹配的控件。请换个名称查找。" : "请先展开目标窗口并刷新控件，也可以使用下方的只读对照。"}</p>}
  </section>;
}

function description(step: Step, action?: string) {
  if ("text" in step) return "填写普通文本 · " + [...step.text].length + " 字符";
  if ("expect" in step) return "点击后检查是否出现「" + step.expect + "」";
  if (action === "select") return "选中";
  if (action === "expand") return step.desired ? "展开" : "收起";
  return step.desired ? "勾选" : "取消勾选";
}

function Workflow({ draft, view, update, locked, recipes, load, forget, save, preview, run }: {
  draft: Draft; view: Snapshot; update: (d: Draft) => void; locked: boolean; recipes: Recipe[];
  load: (r: Recipe) => void; forget: (r: Recipe) => void; save: (name: string) => void;
  preview: () => void; run: (steps: Step[], name: string) => void;
}) {
  const [name, setName] = useState("");
  const [id, setId] = useState("");
  const [remove, setRemove] = useState(false);
  const recipe = recipes.find(r => r.id === id);
  const { steps, preview: checked } = draft;
  const valid = steps.every(s => !("text" in s) || (!!s.text.trim() && [...s.text].length <= 256 && !/[\u0000-\u001f\u007f-\u009f]/.test(s.text)));
  function edit(i: number, delta: -1 | 0 | 1) {
    if (locked) return;
    const items = [...steps];
    const [one] = items.splice(i,1);
    if (delta) items.splice(i + delta,0,one);
    update({steps:items});
  }
  return <section className="panel da-card da-plan" aria-label="本机流程">
    <div className="panel-heading">
      <div className="da-row"><ListOrdered size={18}/><h2>{draft.name || "操作流程"} <span className="da-count">{steps.length} / 8</span></h2></div>
      {steps.length > 0 && <button className="link-button" disabled={locked} onClick={() => update(empty)}>清空步骤</button>}
    </div>
    {steps.length ? <>
      <ol className="da-steps">
        {steps.map((s,i) => {
          const current = checked?.steps[i];
          const c = current || view.controls.find(c => c.ref === s.ref);
          return <li key={i}>
            <b>{i+1}</b>
            <div><strong>{c?.label || "控件需要重新定位"}</strong>
              <p>{description(s,c?.action)}{current?.skip && " · 已满足，将跳过"}</p>
              {"text" in s && <input className="da-text" aria-label={"第"+(i+1)+"步填写内容"} autoComplete="off" spellCheck={false}
                value={s.text} disabled={locked} maxLength={256} onChange={e=>{
                  const text=e.target.value;
                  update({ steps: steps.map((item,index)=>index===i ? {...s,text} : item) });
                }}/>}

            </div>
            <div className="da-edit">
              <button disabled={locked || i===0} aria-label={"上移第"+(i+1)+"步"} title="上移" onClick={() => edit(i,-1)}><ArrowUp size={15}/></button>
              <button disabled={locked || i===steps.length-1} aria-label={"下移第"+(i+1)+"步"} title="下移" onClick={() => edit(i,1)}><ArrowDown size={15}/></button>
              <button disabled={locked} aria-label={"移除第"+(i+1)+"步"} title="移除" onClick={() => edit(i,0)}><X size={16}/></button>
            </div>
          </li>;
        })}
      </ol>
      <div className="da-summary">
        {checked?.ready ? <>
          <div><strong>已预览 · {checked.steps.filter(s=>!s.skip).length} 步待执行</strong>
            <p>{checked.effect === "invoke" ? "包含真实点击，可能提交数据。请核对以上顺序及预期变化。" : "仅核验控件状态。执行中可暂停或停止。"}</p>
          </div>
          <button className="primary" disabled={locked || checked.steps.every(s=>s.skip)} onClick={() => run(steps, draft.name || "流程")}><Play size={15}/>执行流程</button>
        </> : <>
          <p>可以调整顺序或移除步骤。预览会重新核对窗口，不会执行。</p>
          <button className="primary" disabled={locked || !valid} onClick={preview}><Eye size={16}/>预览流程</button>
        </>}
      </div>
      <div className="da-row da-save">
        <input aria-label="流程名称" type="text" maxLength={48} placeholder="给这个流程取名" disabled={locked}
          value={name} onChange={e => setName(e.target.value)} spellCheck={false} autoComplete="off"/>
        <button className="action" disabled={locked || !valid || !name.trim()} onClick={() => save(name.trim())}><Save size={15}/>保存到本机</button>
      </div>
      <p className="da-caption">{valid ? "流程与填写内容仅保存在本机。" : "请为每个输入步骤填写 1 到 256 个字符的单行文本。"}</p>
    </> : <p className="da-empty">{recipes.length ? "在当前窗口重新定位保存的步骤，预览后再执行。" : "选择控件后点「加入流程」，可以编排多步操作并保存到本机。"}</p>}
    {!!recipes.length && !steps.length && <div className="da-row da-save">
      <select aria-label="本机流程" disabled={locked} value={recipe?.id || ""} onChange={e => {setId(e.target.value);setRemove(false);}}>
        <option value="">打开已保存的流程</option>
        {recipes.map(r=><option key={r.id} value={r.id}>{r.name} · {r.count} 步</option>)}
      </select>
      {remove && recipe ? <>
        <button className="action da-stop" disabled={locked} onClick={() => {setRemove(false);forget(recipe);}}>确认删除</button>
        <button className="action" disabled={locked} onClick={() => setRemove(false)}>取消</button>
      </> : <>
        <button className="action" disabled={!recipe || locked} onClick={() => recipe && load(recipe)}><FolderOpen size={15}/>载入预览</button>
        <button className="action" disabled={!recipe || locked} aria-label="删除本机流程" title="删除本机流程" onClick={() => setRemove(true)}><Trash2 size={15}/></button>
      </>}
    </div>}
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
  const [recipes, setRecipes] = useState<Recipe[]>([]);
  const [draft, setDraft] = useState<Draft>(empty);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [pausePending, setPausePending] = useState(false);
  const [pauseError, setPauseError] = useState("");
  const ticket = useRef(0);
  const current = useRef<Job | null>(null);
  const selected = targets.find(t => t.key === key);

  const locked = !!busy || !!progress?.active;
  const session = link?.session;
  useEffect(() => {
    setProgress(null);setPausePending(false);setPauseError("");
    setRecipes([]);setDraft(empty);
    if (!session) return;
    let disposed = false, timer: number | undefined;
    desktop<{items: Recipe[]}>("recipes", { session }).then(r => {
      if (!disposed) setRecipes(r.items);
    }).catch(() => { if (!disposed) setError("读取本机流程失败，请刷新连接。"); });
    async function poll() {
      try {
        const p = await desktop<Progress>("progress",{session});
        if (disposed) return;
        setProgress(old => old?.active || p.active ? p : old);
        if (!p.active) setPauseError("");
      } catch {
        if (disposed) return;
        setProgress(null);
      }
      timer=window.setTimeout(poll,700);
    }
    void poll();
    return () => { disposed = true; window.clearTimeout(timer); };
  }, [session]);
  async function pause() {
    if (!session || !progress?.active || pausePending || busy === "stop") return;
    const id=ticket.current;
    setPauseError("");setPausePending(true);
    try {
      await desktop(progress.stage === "paused" ? "resume" : "pause", {session,operation:progress.operation});
      const p = await desktop<Progress>("progress",{session});
      if (id===ticket.current) setProgress(p);
    } catch (e) {
      if (id===ticket.current) setPauseError(explain(e));
    } finally { setPausePending(false); }
  }

  // Stopping supersedes pending work. A late reply must never restore an old scope.
  async function task(job: Job, work: (active: () => boolean) => Promise<void>) {
    if (job === "stop" ? current.current === "stop" : current.current || progress?.active) return;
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
        setDraft(empty);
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
    setDraft(empty);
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
    const pending = current.current === "run" || !!progress?.active;
    void task("stop", async active => {
      setView(null); setDraft(empty); setComparison(null);
      await desktop("stop", { session: link.session });
      if (!active()) return;
      setLink(null); setTargets([]); setKey(""); setAllow(false);
      if (pending) setError("已断开。已发出的操作可能生效，请先在应用中核对，系统不会自动重试。");
      else setMessage("已停止并断开。");
      const result = await desktop<{ windows: WindowInfo[] }>("list");
      if (active()) setTargets(result.windows);
    });
  }
  function editDraft(value:Draft) {
    if (locked) return;
    setDraft(value);
    setError("");setMessage("");
  }
  function preview() {
    if (!session || !draft.steps.length) return;
    void task("preview", async active => {
      const result=await desktop<Preview>("preview",{session,steps:draft.steps});
      if (!result.ready || result.steps.length !== draft.steps.length) throw "invalid_plan";
      if (active()) setDraft({...draft,preview:result});
    });
  }
  function save(name:string) {
    if (!session || !draft.steps.length) return;
    void task("save", async active => {
      const r=await desktop<Recipe>("save",{session,name,steps:draft.steps});
      if (!active()) return;
      setRecipes(old=>[r,...old.filter(item=>item.id!==r.id)]);
      setMessage("已将「"+r.name+"」保存到本机。");
    });
  }
  function load(r:Recipe) {
    if (!session || !view || view.truncated) return;
    setDraft(empty);
    void task("resolve", async active => {
      const result=await desktop<{steps:Step[];preview:Preview}>("resolve",{session,id:r.id});
      if (!active()) return;
      if (!result.preview?.ready || !result.steps.length || result.steps.length !== result.preview.steps.length) throw "stale_recipe";
      setDraft({name:r.name,...result});
    });
  }
  function forget(r:Recipe) {
    if (!session) return;
    void task("forget", async active => {
      const result=await desktop<{removed:boolean}>("forget",{session,id:r.id});
      if (!result.removed) throw "recipe_not_found";
      if (!active()) return;
      setRecipes(old=>old.filter(item=>item.id!==r.id));
      setMessage("已删除本机流程「"+r.name+"」。");
    });
  }
  function run(steps: Step[], title: string) {
    if (!link || !view || view.truncated || locked || !steps.length || (draft.steps.length && !draft.preview?.ready)) return;
    void task("run", async active => {
      const operation = crypto.randomUUID();
      setDraft(empty); setPauseError(""); setProgress(null);
      const result = await desktop<Receipt>("run", { session: link.session, operation, steps });
      if (!active()) return;
      setProgress(null);
      setView(null); setComparison(null);
      const summary = receiptMessage(result,steps.length);
      if (result.status !== "verified" || summary === errors.UNKNOWN) {
        setError(summary);
        return;
      }
      setMessage(title + " · " + summary);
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
  const agentConfig = JSON.stringify({ mcpServers: { "agentos-desktop": { command: path, args: ["--desktop-agent-mcp"] } } }, null, 2);
  const config = JSON.stringify({ mcpServers: { "agentos-desktop": { command: path, args: ["--desktop-mcp"] } } }, null, 2);
  return <div className="desktop-page">
    <header className="page-head">
      <div><h1>桌面助手</h1>{!link && <p>直接输入指令，或连接一个窗口编排可重复使用的流程。</p>}</div>
      {(!link || !view) && <button className="action" disabled={locked} onClick={refresh}><RefreshCw size={16}/>{link ? "刷新连接" : "刷新窗口"}</button>}
    </header>
    {path && <section className="panel da-card" aria-label="Codex 桌面连接">
      <div className="da-window"><span className="da-symbol"><Monitor size={19}/></span><h2>用 Codex 操作桌面</h2></div>
      <p className="da-hint">直接在 Codex 对话里交代任务。连接后，Codex 可以查找窗口、选择目标、操作控件和核对结果，无需另填模型密钥。</p>
      <details className="da-details"><summary>自动选择窗口的 MCP 配置</summary>
        <p>这个入口允许客户端自行选择窗口、申请读写连接并按需获取窗口图像。会话独立于下方的手动连接。请只接入你信任的本机客户端。</p>
        <pre>{agentConfig}</pre>
        <CopyAction label="复制自动连接配置" text={agentConfig}/>
      </details>
    </section>}
    <LivePanel/>
    <section className="panel da-card" aria-label="窗口连接">
      {link ? <>
        <div className="panel-heading">
          <div className="da-window"><span className="da-symbol"><Monitor size={19}/></span><div>
            <h2>{selected?.id === link.id ? selected.title : link.app}</h2>
            <p>{selected?.id === link.id ? link.app + " · " : ""}{link.allowActions ? "已允许 AI 操作" : "AI 仅可查看和指路"}</p>
          </div></div>
          <div className="buttons">
            <button className="action" disabled={locked} onClick={() => task("observe", active => observe(link, active))}>
              <RefreshCw size={15}/>刷新控件
            </button>
            <button className="action da-stop" disabled={busy === "stop"} onClick={stop}>
              <Square size={14}/>停止并断开
            </button>
          </div>
        </div>
        {progress?.active && (
          <div className="da-progress" role="status">
            <div>
              <strong>{progress.stage === "paused" ? "已暂停" : progress.stage === "checking" ? "正在核对结果" : "正在操作"} · 第 {progress.index} / {progress.total} 步</strong>
              <progress aria-label="当前步骤" max={progress.total} value={progress.index}/>
            </div>
            <button className="action" disabled={pausePending || busy === "stop"} onClick={pause}>
              {progress.stage==="paused" ? <><Play size={14}/>继续</> : <><Pause size={14}/>暂停</>}
            </button>
          </div>
        )}
        <Feedback text={pauseError} error/>
        <p className="da-hint"><kbd>Esc</kbd> <kbd>Esc</kbd> 连按两次可中止任务。断开后，已执行的操作仍会生效。</p>
      </> : <>
        <div className="da-window"><span className="da-symbol"><Monitor size={19}/></span><h2>选择窗口</h2></div>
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
    {busy && !(busy === "run" && progress?.active) && <p role="status" className="da-busy">{activity[busy]}</p>}
    <Feedback error text={error} />
    <Feedback text={message} />
    {view && link && <>
      <Controls key={link.session} view={view} locked={locked} draft={draft} guide={guide} run={run}
        add={step => editDraft({steps:[...draft.steps,step]})}/>
      {!view.truncated && <Workflow key={link.session + "-flow"} draft={draft} view={view} locked={locked}
        recipes={recipes} update={editDraft} preview={preview} load={load} forget={forget} save={save} run={run}/>}
    </>}
    {(path || link) && <section className="panel da-card" aria-label="桌面助手设置">
      {path && <details className="da-details">
        <summary>手动选择窗口的 MCP 配置</summary>
        <p>与自动连接配置二选一。此入口仅开放在这里手动连接的窗口。切换页面或重启客户端后可能仍可访问，用完请停止并断开。</p>
        <pre>{config}</pre>
        <CopyAction label="复制 MCP 配置" text={config}/>
      </details>}
      {link && <Compare result={comparison} busy={locked} onCompare={compare}/>}
    </section>}
  </div>;
}
