import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowLeft, ChevronRight, Download, FolderOpen, Layers3, Play } from "lucide-react";

const tools = [
  ["cheat-engine", "Windows 官方版", "查找本机的 Cheat Engine 并核对文件信息"],
  ["ce-community", "Linux 社区版", "在隔离环境检查界面能否正常绘制"],
  ["cescan", "cescan 命令行", "用相同的合成数据独立计算结果"],
] as const;
const states = {
  ready: "通过", detected: "发现文件", missing: "缺少程序",
  probe_unavailable: "未能验证", permission_required: "需要权限", check_failed: "验证失败",
};
type Receipt = {
  path: string;
  folder: string;
  values: number[];
  candidates: number[][];
  report: {
    runId: string;
    counts: number[];
    capturedAt: string;
    results: { id: string; status: keyof typeof states; summary: string; details: string }[];
  };
};
const steps = ["首次查找", "继续筛选", "锁定候选", "换值复核"];
const explanations = [
  "在 64 个位置中找出所有值为 42 的位置。多个位置相同，还无法确定是哪一个。",
  "只检查上轮留下的位置。其他位置即使碰巧变成 37，也不会被选中。",
  "计数器变为 51 后只剩一个候选。还需要再换一个值验证。",
  "计数器变为 29 后，同一位置再次命中。四轮都匹配，复核通过。",
];
export function CeLab({ back }: { back: () => void }) {
  const [busy, setBusy] = useState<"loading" | "prepare" | "run" | null>("loading");
  const [data, setData] = useState<Receipt | null>(null);
  const [step, setStep] = useState(3);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  useEffect(() => {
    let active = true;
    invoke<Receipt | null>("ce_lab_latest")
      .then((result) => { if (active) setData(result); })
      .catch((err) => { if (active) setError(String(err)); })
      .finally(() => { if (active) setBusy(null); });
    return () => { active = false; };
  }, []);
  async function start(op: "prepare" | "run") {
    setError("");
    setNotice("");
    setBusy(op);
    try {
      if (op === "prepare") {
        setNotice(await invoke<string>("ce_lab_prepare"));
      } else {
        setData(null);
        setStep(3);
        setData(await invoke<Receipt>("ce_lab_run"));
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(null);
    }
  }
  const run = data?.report;
  return (
    <div className="diagnostics ce-lab" aria-busy={!!busy}>
      <button className="link-button ce-back" disabled={!!busy} onClick={back}>
        <ArrowLeft size={15} />返回底层诊断
      </button>
      <header className="page-head">
        <div>
          <h1>CE 实验</h1>
          <p>用一个会变化的计数器，练习从相同数字中找出目标。</p>
        </div>
        <button className="primary" disabled={!!busy} onClick={() => void start("run")}>
          <Play size={15} />{busy === "run" ? "正在验证" : "运行实验"}
        </button>
      </header>
      <div role="status" className="ce-feedback">
        {busy === "run" && "正在生成练习文件，检查 Windows 并在专用 WSL 中验证两个 Linux 工具…"}
        {busy === "prepare" && "正在校验本机依赖，首次下载最多约需 3 分钟…"}
        {busy === "loading" && "正在读取实验记录…"}
        {!busy && notice}
      </div>
      {error && <p role="alert" className="notice warn">{error}</p>}
      <section className="panel ce-demo">
        <div className="diag-line">
          <h2>四轮筛选</h2>
          <span>{run ? "上次实验  " + new Date(run.capturedAt).toLocaleString("zh-CN") : "64 个数字 · 每个 4 字节"}</span>
        </div>
        <div className="ce-steps" role="group" aria-label="查看每一轮">
          {steps.map((name, i) => <button key={name} disabled={!data} aria-pressed={!!data && i === step}
            onClick={() => setStep(i)}>
            <span>0{i + 1}　{name}</span>
            <strong>{data ? data.report.counts[i] + " 个候选" : "值 " + [42,37,51,29][i]}</strong>
            {data && <small>计数器 {data.values[i]}</small>}
          </button>)}
        </div>
        {data ? <div className="ce-lesson">
          <div className="ce-map" aria-hidden="true">
            {Array.from({length: 64}, (_, i) =>
              <i key={i} title={"位置 " + (i+1)}
                className={data.candidates[step].includes(i) ? "kept"
                  : step && data.candidates[step-1].includes(i) ? "removed" : ""} />)}
          </div>
          <div>
            <p>{explanations[step]}</p>
            <span>蓝色标记剩余位置　{data.candidates[step].map(i => i+1).join("、")}</span>
          </div>
        </div> : <p>点击「运行实验」，Studio 会生成四份样本，启动专用环境 AgentOS-Research-025。只使用自制数据，全程不连接其他应用。</p>}
      </section>
      <section className="panel diag-list">
        <h2><Layers3 size={17} />工具验证</h2>
        {tools.map(([id, name, desc]) => {
          const row = run?.results.find((r) => r.id === id);
          return <details key={id} data-component={id} data-status={row?.status ?? "not_checked"}>
            <summary>
              <ChevronRight size={15} className="diag-chevron" />
              <strong>{name}</strong>
              <span className="diag-summary">{row?.status === "ready"
                ? (id === "cescan" ? "独立计算了四轮，结果与 Studio 一致" : "主窗口和教程首页都能正常显示")
                : row?.summary ?? desc}</span>
              <span className="diag-badge">{row ? states[row.status] : busy === "run" ? "检查中" : "待验证"}</span>
            </summary>
            <p>{row?.status === "ready" && row.summary + "。"}{row?.details ?? desc}</p>
          </details>;
        })}
      </section>
      {data && <div className="diag-file">
        <button className="action" disabled={!!busy} onClick={() =>
          void invoke("ce_lab_open_folder", { runId: data.report.runId }).catch((e) => setError(String(e)))}>
          <FolderOpen size={16} />打开练习目录
        </button>
        <div>
          <strong>四份数据和一份标签表</strong>
          <p>01.bin 至 04.bin 保存每轮的数值。AgentOS.CT 只列出四轮结果，供 CE 打开核对。</p>
          <code className="ce-folder" data-report={data.path}>{data.folder}</code>
        </div>
      </div>}
      <details className="ce-help">
        <summary>运行条件与许可</summary>
        <p>Linux 需要专用 WSL 和已核验的 wleeaf 1.3.1 发行包。下方按钮只会按需下载约 26 MB 的 Debian 依赖，保存在实验目录。工具的分发许可需另行审核。</p>
        <button className="action" disabled={!!busy} onClick={() => void start("prepare")}>
          <Download size={15} />准备 Linux 依赖
        </button>
      </details>
    </div>
  );
}
