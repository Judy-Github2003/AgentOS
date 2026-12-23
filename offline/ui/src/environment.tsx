import { invoke } from "@tauri-apps/api/core";
import {
  ArrowDownToLine,
  ChevronRight,
  ClipboardList,
  Download,
  ListFilter,
  RefreshCw,
  ScanLine,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import "./environment.css";

type Profile = {
  id: string;
  name: string;
  description: string;
  requiredIds: string[];
};

type Component = {
  componentId: string;
  name: string;
  scope: string;
  category: string;
  profiles: string[];
  detectedVersion?: string;
  requiredVersion?: string;
  status: string;
  reason: string;
  officialSource?: string;
  license?: string;
  postCheck?: string;
  installAction?: string;
  risk?: string;
  probeVersion?: string;
  lastCheckedAt?: string;
  installable: boolean;
  requiresAdmin: boolean;
  requiresRestart: boolean;
};

type Distro = { name: string; version?: number; state?: string; stateAtScan?: string; selected?: boolean; probeStatus?: string; managed: boolean; inspected?: boolean; details?: Record<string,string> };
type ScanRequest = { profile: string | null; distroNames: string[]; validateOwned?: boolean };
type Snapshot = {
  capturedAt: string;
  snapshotId?: string;
  snapshotWarning?: string;
  profiles: Profile[];
  checks: Component[];
  distros: Distro[];
  notes: string[];
};

type SavedSnapshot = { id: string; capturedAt: string; componentCount: number; distroCount: number };
type SnapshotChanges = { changes: {key: string; kind: string; before: unknown; after: unknown}[] };

type PlanItem = {
  componentId: string;
  name: string;
  scope: string;
  source: string;
  checksumSource?: string;
  version: string;
  sha256: string;
  license: string;
  publisher: string;
  estimatedBytes?: number;
  method?: string;
  actions?: string[];
  transactionPreview?: string;
  requiresAdmin: boolean;
  requiresRestart: boolean;
  postCheck: string;
  rollback: string;
  risk: string;
  dependencies?: string[];
};

type Plan = {
  id: string;
  scope?: string;
  transactionPreview?: string;
  rootApproval?: { proof: string; defaultUid: number; actor: "wsl-root" } | null;
  items: PlanItem[];
  unavailable: { componentId: string; reason: string }[];
};

type Receipt = {
  componentId: string;
  name: string;
  version: string;
  status: string;
  startedAt: string;
  finishedAt: string;
  source: string;
  sha256: string;
  message: string;
  installPath?: string;
  planId?: string;
  scope?: string;
  logs?: { action?: string; exitCode?: number; stdout?: string; stderr?: string }[];
};

const profileLabels: Record<string, string> = {
  "core-runtime": "日常运行",
  "browser-automation": "浏览器自动化",
  "build-development": "开发与构建",
  discovery: "技术研究",
  "vm-provider": "虚拟机平台",
  "linux-desktop": "Linux 桌面",
  "mall-lab": "Mall 实验",
};

const categoryLabels: Record<string, string> = {
  runtime: "AgentOS 运行环境",
  "windows-host": "Windows 宿主",
  linux: "Linux 发行版",
  virtualization: "虚拟化平台",
  toolchain: "开发工具链",
  discovery: "Discovery 组件",
  browser: "Browser Pack",
  mall: "Mall 实验组件",
};

const statusLabels: Record<string, string> = {
  ready: "已就绪",
  already_ready: "已安装",
  missing: "缺失",
  version_mismatch: "版本不符",
  incompatible: "不兼容",
  permission_required: "需要权限",
  restart_required: "需要重启",
  manual_action: "需人工处理",
  optional: "可选",
  experimental: "仅研发",
  not_applicable: "不适用",
  not_checked: "未检查",
  skipped_by_profile: "按配置跳过",
  probe_unavailable: "探针不可用",
  check_failed: "检查失败",
  postcheck_failed: "安装后复验失败",
  permission_denied: "授权未通过",
};

const developmentProfiles = new Set(["build-development", "discovery"]);

function scopeLabel(scope: string) {
  if (scope === "windows") return "Windows";
  if (scope.startsWith("wsl:")) return scope.slice(4) + " · WSL";
  return scope;
}

function distroState(state?: string) {
  if (/running/i.test(state ?? "")) return "运行中";
  if (/stopped/i.test(state ?? "")) return "已停止";
  return state ?? "状态未知";
}

function dateLabel(raw?: string) {
  if (!raw) return "时间未知";
  const timestamp = /^\d{10}(?:\d{3})?$/.test(raw) ? Number(raw) : raw;
  const date = new Date(typeof timestamp === "number" && timestamp < 1e12 ? timestamp * 1000 : timestamp);
  return Number.isNaN(date.getTime()) ? raw : date.toLocaleString("zh-CN", { hour12: false });
}

function statusLabel(status: string) {
  return statusLabels[status.toLowerCase()] ?? status;
}

function Status({ status }: { status: string }) {
  const kind = status.toLowerCase();
  const tone = ["ready", "already_ready"].includes(kind)
    ? "ready"
    : ["optional", "experimental", "not_applicable", "not_checked", "skipped_by_profile"].includes(kind)
      ? "quiet"
      : "attention";
  return <span className={"env-status " + tone}>{statusLabel(status)}</span>;
}

function planSize(bytes?: number) {
  if (!bytes) return "大小由下载源提供";
  return bytes >= 1024 ** 2
    ? (bytes / 1024 ** 2).toFixed(1) + " MB"
    : Math.ceil(bytes / 1024) + " KB";
}

function Checks({
  checks,
  profile,
  selected,
  installScope,
  onSelect,
}: {
  checks: Component[];
  profile?: Profile;
  selected: string[];
  installScope: string;
  onSelect: (id: string) => void;
}) {
  const categories = [...new Set([...Object.keys(categoryLabels), ...checks.map((item) => item.category)])];
  return (
    <div className="env-categories">
      {categories.map((category) => {
        const group = checks.filter((item) => item.category === category);
        if (!group.length) return null;
        return (
          <section className="panel env-category" key={category}>
            <header className="env-section-head">
              <h2>{categoryLabels[category] ?? category}</h2>
              <small>{group.length} 项</small>
            </header>
            <div className="env-components">
              {group.map((item) => {
                const required = profile?.requiredIds.includes(item.componentId);
                const supported = profile && (required || item.profiles.includes(profile.id));
                const role = !profile
                  ? ""
                  : required
                    ? "此配置必需"
                    : supported
                      ? developmentProfiles.has(profile.id) ? "研发可选" : "此配置可选"
                      : "此配置不适用";
                const canInstall = item.scope === installScope && item.installable && !["ready", "not_applicable"].includes(item.status.toLowerCase());
                return (
                  <div className="env-component" key={item.scope + " " + item.componentId}>
                    <div className="env-component-top">
                      {canInstall && (
                        <input
                          type="checkbox"
                          aria-label={"选择补齐 " + item.name}
                          checked={selected.includes(item.componentId)}
                          onChange={() => onSelect(item.componentId)}
                        />
                      )}
                      <strong>{item.name}</strong>
                      <Status status={item.status} />
                    </div>
                    <p className="env-component-meta">
                      {scopeLabel(item.scope)}
                      {role && " · " + role}
                      {item.detectedVersion && " · " + item.detectedVersion}
                    </p>
                    <p className="env-reason">{item.reason}</p>
                    <details className="env-details">
                      <summary>组件详情</summary>
                      <dl className="env-fields">
                        <div><dt>版本要求</dt><dd>{item.requiredVersion ?? "按配置要求"}</dd></div>
                        <div><dt>许可证</dt><dd>{item.license ?? "见官方来源"}</dd></div>
                        {item.officialSource && <div><dt>官方来源</dt><dd>{item.officialSource}</dd></div>}
                        {item.risk && <div><dt>风险</dt><dd>{item.risk}</dd></div>}
                        {item.installAction && <div><dt>处理方式</dt><dd>{item.installAction}</dd></div>}
                        {item.postCheck && <div><dt>复验</dt><dd>{item.postCheck}</dd></div>}
                        {item.probeVersion && <div><dt>探测版本</dt><dd>{item.probeVersion}</dd></div>}
                        <div>
                          <dt>权限与重启</dt>
                          <dd>{item.requiresAdmin ? "需要管理员权限" : "当前用户权限"} · {item.requiresRestart ? "需重启" : "无需重启"}</dd>
                        </div>
                      </dl>
                    </details>
                  </div>
                );
              })}
            </div>
          </section>
        );
      })}
    </div>
  );
}

function ReviewPlan({
  plan,
  onClose,
  onInstall,
  lookup,
}: {
  plan: Plan;
  onClose: () => void;
  onInstall: (rootProof?: string) => void;
  lookup: (id: string) => string;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [authorizeRoot, setAuthorizeRoot] = useState(false);
  useEffect(() => { dialog.current?.showModal(); }, []);
  return (
    <dialog
      className="env-dialog"
      ref={dialog}
      aria-labelledby="env-plan-title"
      onCancel={(event) => { event.preventDefault(); onClose(); }}
    >
      <header>
        <h2 id="env-plan-title">确认安装计划</h2>
        <p>核对来源、版本和权限。确认后在所选范围下载组件，校验发行版签名或固定 SHA-256，再执行安装。</p>
      </header>
      <div className="env-plan-body">
        {plan.transactionPreview && <details className="env-details" open={Boolean(plan.rootApproval)}><summary>查看完整包事务</summary><pre>{plan.transactionPreview}</pre></details>}
        {plan.items.map((item) => (
          <section className="env-plan-item" key={item.componentId}>
            <div className="env-component-top">
              <strong>{item.name}</strong>
              <span className="env-status quiet">{item.version}</span>
            </div>
            <dl className="env-fields">
              <div><dt>安装范围</dt><dd>{scopeLabel(item.scope)}</dd></div>
              <div><dt>下载大小</dt><dd>{planSize(item.estimatedBytes)}</dd></div>
              <div><dt>发布者</dt><dd>{item.publisher}</dd></div>
              <div><dt>许可证</dt><dd>{item.license}</dd></div>
              <div><dt>下载地址</dt><dd>{item.source}</dd></div>
              {item.checksumSource && <div><dt>哈希来源</dt><dd>{item.checksumSource}</dd></div>}
              <div><dt>校验</dt><dd>{item.sha256 ? <code>{item.sha256}</code> : "由发行版签名仓库校验"}</dd></div>
              {!!item.actions?.length && <div><dt>操作</dt><dd>{item.actions.join(" · ")}</dd></div>}
              {item.transactionPreview && <div><dt>预览</dt><dd><pre>{item.transactionPreview}</pre></dd></div>}
              {!!item.dependencies?.length && <div><dt>依赖</dt><dd>{item.dependencies.map(lookup).join("、")}</dd></div>}
              <div><dt>权限与重启</dt><dd>{item.requiresAdmin ? "需管理员权限" : "当前用户权限"} · {item.requiresRestart ? "需重启" : "无需重启"}</dd></div>
              <div><dt>风险</dt><dd>{item.risk}</dd></div>
              <div><dt>安装后复验</dt><dd>{item.postCheck}</dd></div>
              <div><dt>恢复方式</dt><dd>{item.rollback}</dd></div>
            </dl>
          </section>
        ))}
        {plan.unavailable.length > 0 && (
          <section className="env-plan-item">
            <h3>需要人工处理</h3>
            {plan.unavailable.map((item) => (
              <p key={item.componentId}><strong>{lookup(item.componentId)}</strong> · {item.reason}</p>
            ))}
          </section>
        )}
      </div>
      {plan.rootApproval && (
        <div className="env-root-consent">
          <label>
            <input type="checkbox" checked={authorizeRoot} onChange={(event) => setAuthorizeRoot(event.target.checked)} />
            以受控管理员权限执行此安装计划
          </label>
          <p>仅安装上方事务列出的软件包。Studio 会用选中发行版的 root 运行安装，再以默认用户（UID {plan.rootApproval.defaultUid}）复验。</p>
        </div>
      )}
      <footer className="buttons env-dialog-actions">
        <button className="action" autoFocus onClick={onClose}>{plan.items.length ? "取消" : "关闭"}</button>
        {plan.items.length > 0 && (
          <button className="primary" disabled={Boolean(plan.rootApproval) && !authorizeRoot} onClick={() => onInstall(authorizeRoot ? plan.rootApproval?.proof : undefined)}>
            <Download size={16} aria-hidden="true" /> 确认并安装 {plan.items.length} 项
          </button>
        )}
      </footer>
    </dialog>
  );
}

export function EnvironmentPage({ openDiagnostics }: { openDiagnostics: () => void }) {
  const [profileId, setProfileId] = useState("core-runtime");
  const [distroNames, setDistroNames] = useState<string[]>([]);
  const [installScope, setInstallScope] = useState("windows");
  const [saved, setSaved] = useState<SavedSnapshot[]>([]);
  const [older, setOlder] = useState("");
  const [newer, setNewer] = useState("");
  const [changes, setChanges] = useState<SnapshotChanges>();
  const [snapshotError, setSnapshotError] = useState("");
  const [snapshot, setSnapshot] = useState<Snapshot>();
  const [lastRequest, setLastRequest] = useState<ScanRequest>();
  const [selected, setSelected] = useState<string[]>([]);
  const [receipts, setReceipts] = useState<Receipt[]>([]);
  const [historyError, setHistoryError] = useState("");
  const [plan, setPlan] = useState<Plan>();
  const [needsAttention, setNeedsAttention] = useState(false);
  const [busy, setBusy] = useState("");
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const [exportPath, setExportPath] = useState("");

  useEffect(() => {
    invoke<Receipt[]>("environment_history")
      .then(setReceipts)
      .catch((cause) => setHistoryError(String(cause)));
    void refreshSnapshots();
  }, []);

  const allChecks = snapshot?.checks ?? [];
  const profile = snapshot?.profiles.find((entry) => entry.id === profileId);
  const selectedGuest = distroNames.length === 1 ? distroNames[0] : undefined;
  const guestTargets = snapshot?.distros.filter((entry) => !/^docker-desktop(?:-data)?$/i.test(entry.name)) ?? [];
  const profileIds = [...new Set([...Object.keys(profileLabels), ...(snapshot?.profiles.map((entry) => entry.id) ?? [])])];
  const relevantChecks = allChecks.filter((item) => item.status !== "not_checked" || item.componentId === "wsl-distro");
  const checks = needsAttention
    ? relevantChecks.filter((item) => !["ready", "optional", "experimental", "not_applicable", "not_checked", "skipped_by_profile"].includes(item.status.toLowerCase()))
    : relevantChecks;
  const requiredIds = profile?.requiredIds ?? [];
  const confirmed = requiredIds.filter((id) => allChecks.some((item) => item.componentId === id && item.status.toLowerCase() === "ready"));
  const profileNeedsAction = requiredIds.filter((id) =>
    allChecks.some((item) => item.componentId === id && item.scope === installScope &&
      !["ready", "not_applicable"].includes(item.status.toLowerCase())));
  const installTargets = guestTargets.filter((item) =>
    allChecks.some((check) => check.scope === "wsl:" + item.name && check.installable));
  const showOwnedValidation = selectedGuest && ["AgentOS-Mall-Hardening-025", "AgentOS-Env-Debian025"].includes(selectedGuest);
  const startsStopped = guestTargets.some((entry) => distroNames.includes(entry.name) && entry.state !== "running");

  async function refreshSnapshots() {
    try {
      const list = await invoke<SavedSnapshot[]>("environment_snapshot_list");
      setSaved(list);
      setNewer(list[0]?.id ?? "");
      setOlder(list[1]?.id ?? "");
      setChanges(undefined);
      setSnapshotError("");
    } catch (cause) {
      setSnapshotError(String(cause));
    }
  }

  async function compareSnapshots() {
    try {
      setSnapshotError("");
      setChanges(await invoke<SnapshotChanges>("environment_snapshot_diff", { before: older, after: newer }));
    } catch (cause) {
      setSnapshotError(String(cause));
    }
  }
  const outdatedSelection = !!snapshot && !!lastRequest?.profile && lastRequest.profile !== profileId;

  function selectComponent(id: string) {
    setSelected((old) => old.includes(id) ? old.filter((item) => item !== id) : [...old, id]);
  }

  async function getSnapshot(request: ScanRequest) {
    const next = await invoke<Snapshot>("environment_scan", { ...request, sourceSnapshotId: snapshot?.snapshotId });
    setSnapshot(next);
    if (next.snapshotWarning) setSnapshotError(next.snapshotWarning);
    else await refreshSnapshots();
    setLastRequest(request);
    setSelected((current) => current.filter((id) => next.checks.some((item) =>
      item.componentId === id && item.scope === installScope && item.installable && item.status.toLowerCase() !== "ready",
    )));
  }

  async function scan(request: ScanRequest) {
    setBusy("scan");
    setError("");
    setNotice("");
    setExportPath("");
    try {
      await getSnapshot(request);
    } catch (cause) {
      setError("环境检查未完成。");
      setNotice(String(cause));
    } finally {
      setBusy("");
    }
  }

  async function makePlan(componentIds: string[]) {
    setBusy("plan");
    setError("");
    setNotice("");
    try {
      const distro = installScope.startsWith("wsl:") ? installScope.slice(4) : null;
      setPlan(await invoke<Plan>("environment_plan", { componentIds, distro }));
    } catch (cause) {
      setError("未能生成安装计划。");
      setNotice(String(cause));
    } finally {
      setBusy("");
    }
  }

  async function install(approvedPlan: Plan, rootProof?: string) {
    setPlan(undefined);
    setBusy("install");
    setError("");
    setNotice("");
    try {
      const result = await invoke<Receipt[]>("environment_install", { planId: approvedPlan.id, approved: true, rootProof });
      setReceipts((history) => [...result, ...history]);
      setSelected([]);
      const failed = result.filter((receipt) => !["READY", "ALREADY_READY"].includes(receipt.status.toUpperCase())).length;
      setNotice(failed ? "部分组件未完成安装，请查看安装历史。" : "安装及组件复验已完成。");
      if (lastRequest) {
        try {
          await getSnapshot({ ...lastRequest, distroNames: installScope.startsWith("wsl:") ? [installScope.slice(4)] : lastRequest.distroNames });
        } catch (cause) {
          setError("安装结果已保存，但环境复查失败。");
          setNotice(String(cause));
        }
      }
    } catch (cause) {
      setError("未能完成安装。");
      setNotice(String(cause));
    } finally {
      setBusy("");
    }
  }

  async function exportSnapshot() {
    if (!snapshot) return;
    setBusy("export");
    setError("");
    setNotice("");
    try {
      const exported = await invoke<string>("environment_export", { snapshot });
      setExportPath(exported);
    } catch (cause) {
      setError("未能导出诊断报告。");
      setNotice(String(cause));
    } finally {
      setBusy("");
    }
  }

  return (
    <div className="env-page" aria-busy={!!busy}>
      <header className="page-head">
        <div>
          <h1>环境与组件</h1>
          <p>按使用场景检查本机环境，选择需要补齐的组件。</p>
        </div>
        <button className="primary" disabled={!!busy} onClick={() => void scan({ profile: null, distroNames: [] })}>
          <ScanLine size={17} aria-hidden="true" /> 检查全部环境
        </button>
      </header>

      <section className="panel env-panel" aria-labelledby="env-profile-title">
        <div className="env-section-head">
          <h2 id="env-profile-title">用途配置</h2>
          {snapshot && <small>上次检查 {dateLabel(snapshot.capturedAt)}</small>}
        </div>
        <div className="env-profiles" aria-label="选择用途配置">
          {profileIds.map((id) => (
            <button
              className="env-profile"
              aria-pressed={profileId === id}
              disabled={!!busy}
              key={id}
              onClick={() => setProfileId(id)}
            >
              {profileLabels[id] ?? snapshot?.profiles.find((item) => item.id === id)?.name ?? id}
            </button>
          ))}
        </div>
        {profile?.description && <p className="env-profile-description">{profile.description}</p>}
        {requiredIds.length > 0 && (
          <p className="env-progress">
            <strong>{confirmed.length} / {requiredIds.length}</strong> 项必需组件已确认
            {outdatedSelection && " · 请检查新选定的配置"}
          </p>
        )}
        {guestTargets.length > 0 && (
          <fieldset className="env-scan-targets" disabled={!!busy}>
            <legend>选择 WSL 发行版</legend>
            <p>留空时只检查运行中的发行版。</p>
            {guestTargets.map((item) => (
              <label key={item.name}>
                <input type="checkbox" checked={distroNames.includes(item.name)} onChange={() =>
                  setDistroNames((names) => names.includes(item.name) ? names.filter((name) => name !== item.name) : [...names, item.name])
                } />
                {item.name} · {distroState(item.state)}
              </label>
            ))}
          </fieldset>
        )}
        <div className="env-buttons">
          {profileId === "discovery" && (
            <button className="action" disabled={!!busy} onClick={openDiagnostics}>
              打开底层诊断
            </button>
          )}
          <button className="action" disabled={!!busy} onClick={() => void scan({ profile: profileId, distroNames })}>
            <ScanLine size={16} aria-hidden="true" /> {startsStopped ? "启动所选并检查" : "检查选定配置"}
          </button>
          {showOwnedValidation && selectedGuest && (
            <button className="action" disabled={!!busy} onClick={() => void scan({ profile: "discovery", distroNames: [selectedGuest], validateOwned: true })}>
              验证独立环境的样例程序
            </button>
          )}
          {lastRequest && (
            <button className="action" disabled={!!busy} onClick={() => void scan(lastRequest)}>
              <RefreshCw size={15} aria-hidden="true" /> 重新验证
            </button>
          )}
        </div>
        {startsStopped && <p className="env-scope-note">确认检查时会启动所选的已停止发行版。</p>}
      </section>

      {busy && (
        <p className="env-operation" role="status">
          {({ scan: "正在检查环境。较慢的组件检查会按时限结束。", plan: "正在生成安装计划。", install: "正在校验、安装并复验所选组件。", export: "正在写入诊断报告。" } as Record<string, string>)[busy]}
        </p>
      )}
      {error && <div className="notice warn" role="alert"><strong>{error}</strong>{notice && <pre>{notice}</pre>}</div>}
      {!error && notice && <p className="notice good" role="status">{notice}</p>}
      {exportPath && <div className="notice good" role="status">诊断报告已保存 <code className="env-export-path">{exportPath}</code></div>}

      {snapshot && (
        <>
          {!!snapshot.distros.length && (
            <details className="panel env-panel env-distros">
              <summary>Windows 与 Linux 发行版</summary>
              <ul>
                {snapshot.distros.map((item) => (
                  <li key={item.name}>
                    <strong>{item.name}</strong>
                    <span>
                      {item.version ? "WSL " + item.version + " · " : ""}
                      {distroState(item.state)}
                      {item.managed && " · AgentOS 管理"}
                      {item.probeStatus && " · " + statusLabel(item.probeStatus)}
                      {item.stateAtScan && item.stateAtScan !== item.state && " · 扫描前" + distroState(item.stateAtScan)}
                      {item.details?.["wsl-distro"] && " · " + item.details["wsl-distro"]}
                      {item.details?.kernel && " · " + item.details.kernel}
                    </span>
                  </li>
                ))}
              </ul>
            </details>
          )}
          <div className="env-actions" aria-label="处理检查结果">
            <label className="env-scope">
              安装位置
              <select value={installScope} onChange={(event) => {
                setInstallScope(event.target.value);
                setSelected([]);
              }} disabled={!!busy}>
                <option value="windows">Windows 当前用户</option>
                {installTargets.map((entry) => <option key={entry.name} value={"wsl:" + entry.name}>{entry.name}</option>)}
              </select>
            </label>
            <button className="action" disabled={!!busy || !selected.length} onClick={() => void makePlan(selected)}>
              <ClipboardList size={16} aria-hidden="true" /> 补齐所选组件{selected.length ? " (" + selected.length + ")" : ""}
            </button>
            <button className="action" disabled={!!busy || outdatedSelection || !profileNeedsAction.length} onClick={() => void makePlan(profileNeedsAction)}>
              补齐当前配置
            </button>
            <button className="action" aria-pressed={needsAttention} onClick={() => setNeedsAttention((value) => !value)}>
              <ListFilter size={16} aria-hidden="true" /> {needsAttention ? "显示全部结果" : "只看待处理"}
            </button>
            <button className="action" disabled={!!busy} onClick={() => void exportSnapshot()}>
              <ArrowDownToLine size={16} aria-hidden="true" /> 导出诊断报告
            </button>
          </div>
          {checks.length
            ? <Checks checks={checks} profile={profile} selected={selected} installScope={installScope} onSelect={selectComponent} />
            : <p className="env-operation">当前范围没有{needsAttention ? "待处理的" : ""}检查结果。</p>}
          <details className="panel env-panel env-distros">
            <summary>诊断日志</summary>
            {snapshot.notes?.length ? (
              <ul className="env-notes">{snapshot.notes.map((note, index) => <li key={index}>{note}</li>)}</ul>
            ) : <p>本次检查没有额外的诊断消息。</p>}
          </details>
        </>
      )}

      <details className="panel env-panel env-history">
        <summary>环境快照 {saved.length > 0 && <small>{saved.length} 份</small>}</summary>
        <p>每次检查后自动保存。选择两个快照可查看同一环境范围内的版本和状态变化。</p>
        {snapshotError && <p role="alert">{snapshotError}</p>}
        {saved.length >= 2 && (
          <div className="env-buttons">
            <label className="env-scope">较早快照
              <select value={older} onChange={(event) => setOlder(event.target.value)}>
                {saved.map((entry) => <option value={entry.id} key={entry.id}>{dateLabel(entry.capturedAt)} · {entry.componentCount} 项</option>)}
              </select>
            </label>
            <label className="env-scope">较新快照
              <select value={newer} onChange={(event) => setNewer(event.target.value)}>
                {saved.map((entry) => <option value={entry.id} key={entry.id}>{dateLabel(entry.capturedAt)} · {entry.componentCount} 项</option>)}
              </select>
            </label>
            <button className="action" disabled={!older || !newer || older === newer} onClick={() => void compareSnapshots()}>对比快照</button>
          </div>
        )}
        {changes && <p role="status">发现 {changes.changes.length} 项变化。</p>}
        {changes?.changes.map((change) => (
          <details className="env-receipt" key={change.key}>
            <summary>{change.key} · {({ added:"新增", removed:"移除", changed:"已变化" } as Record<string,string>)[change.kind] ?? statusLabel(change.kind)}</summary>
            <pre>{JSON.stringify({ "较早":change.before, "较新":change.after }, null, 2)}</pre>
          </details>
        ))}
      </details>

      <details className="panel env-panel env-history">
        <summary>安装历史 {receipts.length > 0 && <small>{receipts.length} 条</small>}</summary>
        {historyError && <p role="alert">读取历史记录失败。 {historyError}</p>}
        {!receipts.length && !historyError && <p>尚无安装记录。</p>}
        {receipts.map((receipt, index) => (
          <details className="env-receipt" key={receipt.componentId + receipt.startedAt + index}>
            <summary>
              <ChevronRight size={15} aria-hidden="true" />
              <strong>{receipt.name} {receipt.version}</strong>
              <Status status={receipt.status} />
            </summary>
            <p>{receipt.message}</p>
            <dl className="env-fields">
              <div><dt>开始</dt><dd>{dateLabel(receipt.startedAt)}</dd></div>
              <div><dt>结束</dt><dd>{dateLabel(receipt.finishedAt)}</dd></div>
              <div><dt>下载地址</dt><dd>{receipt.source}</dd></div>
              <div><dt>SHA-256</dt><dd><code>{receipt.sha256}</code></dd></div>
              {receipt.planId && <div><dt>安装计划</dt><dd><code>{receipt.planId}</code></dd></div>}
              {receipt.scope && <div><dt>安装范围</dt><dd>{scopeLabel(receipt.scope)}</dd></div>}
              {!!receipt.logs?.length && <div><dt>安装与复验日志</dt><dd><pre>{JSON.stringify(receipt.logs, null, 2)}</pre></dd></div>}
              {receipt.installPath && <div><dt>安装路径</dt><dd>{receipt.installPath}</dd></div>}
            </dl>
          </details>
        ))}
      </details>

      {plan && <ReviewPlan
        plan={plan}
        onClose={() => { setPlan(undefined); void invoke("environment_cancel", { planId: plan.id }).catch(() => undefined); }}
        onInstall={(rootProof) => void install(plan, rootProof)}
        lookup={(id) => allChecks.find((item) => item.componentId === id)?.name ?? id}
      />}
    </div>
  );
}
