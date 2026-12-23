import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { Activity, ArrowRight, CheckCircle2, ChevronRight, FileText, ListChecks, Monitor, Play, Terminal, FlaskConical } from "lucide-react";
import { CeLab } from "./ce-lab";
import "./diagnostics.css";

const labels = { windows: "仅 Windows", research: "仅 WSL", all: "全部自检" };
type Target = keyof typeof labels;
const statusLabels = {
  ready: "已通过", detected: "已检测到", missing: "缺少组件",
  probe_unavailable: "未能检查", check_failed: "自检失败",
  permission_required: "需要权限", license_review_required: "许可待审",
};
type Check = { id: string; status: keyof typeof statusLabels; summary: string; details: string };
type Receipt = {
  path: string | null;
  saveError: string | null;
  report: {
    target: Target;
    runId: string;
    durationMs: number;
    capturedAt: string;
    results: Check[];
  };
};
const groups = [
  {
    target: "windows", title: "Windows 本机", icon: Monitor,
    rows: [
      ["windows-uia", "Windows UI Automation", "读取当前 Studio 窗口的一级控件"],
      ["frida", "Frida", "启动本机后端，核对设备类型和版本"],
    ],
  },
  {
    target: "research", title: "WSL 研究环境", icon: Terminal,
    rows: [
      ["ebpf", "eBPF Map", "写入和读回临时内核数据表"],
      ["uprobe", "Uprobe / Uretprobe", "核对自有程序的函数进入和返回次数"],
      ["ld-preload", "LD_PRELOAD", "检查多线程调用的返回值和错误码"],
      ["frida-gum", "Frida Gum", "重复挂接和分离自有样例，核对回调次数"],
    ],
  },
  {
    target: "windows", title: "来源与许可", icon: ListChecks,
    rows: [
      ["cheat-engine", "Cheat Engine · Windows", "检查常用目录和文件版本"],
      ["ce-community", "Linux 社区版", "核对图形界面的分发条件"],
      ["cescan", "cescan", "单独记录命令行工具和依赖的分发条件"],
    ],
  },
] as const;

export function DiagnosticsPage({ openEnvironment }: { openEnvironment: () => void }) {
  const [lab, setLab] = useState(false);
  const [target, setTarget] = useState<Target>("windows");
  const [busy, setBusy] = useState<"loading" | "running" | null>("loading");
  const [receipt, setReceipt] = useState<Receipt | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    invoke<Receipt | null>("diagnostics_latest")
      .then((saved) => {
        if (active && saved) {
          setReceipt(saved);
          setTarget(saved.report.target);
        }
      })
      .catch((reason) => { if (active) setError(String(reason)); })
      .finally(() => { if (active) setBusy(null); });
    return () => { active = false; };
  }, []);

  async function run() {
    setError("");
    setBusy("running");
    try {
      setReceipt(await invoke<Receipt>("diagnostics_run", { target }));
    } catch (reason) {
      setError(String(reason));
      setReceipt(null);
    } finally {
      setBusy(null);
    }
  }

  const current = !busy && receipt?.report.target === target ? receipt : null;
  const results = current?.report.results ?? [];
  const passed = results.filter((row) => row.status === "ready").length;
  const pending = results.filter((row) => row.status === "license_review_required").length;
  const attention = results.length - passed - pending;
  const running = busy === "running";
  if (lab) return <CeLab back={() => setLab(false)} />;
  return (
    <div className="diagnostics" aria-busy={!!busy}>
      <header className="page-head">
        <div>
          <h1>底层诊断</h1>
          <p>用 AgentOS 自有样例验证本机能力，点击每项结果可查看详情。</p>
        </div>
        <div className="ce-actions">
        <button className="action" onClick={() => setLab(true)} disabled={!!busy}>
          <FlaskConical size={16} />CE 实验
        </button>
        <button className="primary" onClick={() => void run()} disabled={!!busy}>
          {running ? <Activity size={16} /> : <Play size={15} />}
          {running ? "正在自检" : "运行自检"}
        </button>
        </div>
      </header>
      <section className="panel diag-scope">
        <div className="diag-line">
          <h2>检查范围</h2>
          <div className="diag-options" role="group" aria-label="检查范围">
            {(Object.keys(labels) as Target[]).map((key) => (
              <button key={key} disabled={!!busy} aria-pressed={target === key}
                onClick={() => { setTarget(key); setError(""); }}>
                {labels[key]}
              </button>
            ))}
          </div>
        </div>
        <p>{target === "windows"
          ? "只检查当前 Studio 窗口、Frida 本地后端与组件许可。"
          : "运行时会启动专用发行版 AgentOS-Research-025，测试后自动清理临时样例。"}</p>
      </section>
      <div role="status" className="diag-status">
        {busy === "loading" && "正在读取上次结果…"}
        {running && "正在运行样例，完成后会自动保存本次报告。"}
        {current && <>
          <strong>{passed} 项通过</strong>
          {attention > 0 && <span>{attention} 项需处理</span>}
          {pending > 0 && <span>{pending} 项许可待审</span>}
          <span className="diag-date">上次自检 {new Date(current.report.capturedAt).toLocaleString("zh-CN")} · {(current.report.durationMs / 1000).toFixed(1)} 秒</span>
        </>}
      </div>
      {(error || current?.saveError) && <div className="notice warn" role="alert">{error || current?.saveError}</div>}
      {groups.filter((group) => target === "all" || group.target === target).map(({ title, icon: Icon, rows }) => (
        <section className="panel diag-list" key={title}>
          <h2><Icon size={17} aria-hidden="true" />{title}</h2>
          {rows.map(([id, name, description]) => {
            const check = results.find((row) => row.id === id);
            return (
              <details key={id} data-component={id} data-status={check?.status ?? "not_checked"}>
                <summary>
                  <ChevronRight size={15} className="diag-chevron" aria-hidden="true" />
                  <strong>{name}</strong>
                  <span className="diag-summary">{check?.summary ?? description}</span>
                  <span className="diag-badge">
                    {check?.status === "ready" && <CheckCircle2 size={13} aria-hidden="true" />}
                    {check ? statusLabels[check.status] : running ? "检查中" : "待检查"}
                  </span>
                </summary>
                <p>{check?.details ?? (title === "来源与许可"
                  ? "仅核对组件清单和许可信息，保留人工审核。"
                  : "选择检查范围后点击「运行自检」，这里会显示实际结果。")}</p>
              </details>
            );
          })}
        </section>
      ))}
      {current?.path && <div className="diag-file"><FileText size={16} /><div>
        <strong>本次报告已保存</strong>
        <code className="diag-path">{current.path}</code>
        <p>已授权的 AI 客户端可通过 diagnostics.latest 读取最新状态摘要。</p>
      </div></div>}
      <button type="button" className="link-button" onClick={openEnvironment}>
        检查安装环境 <ArrowRight size={15} />
      </button>
    </div>
  );
}
