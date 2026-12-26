import { invoke } from "@tauri-apps/api/core";
import {
  AlertCircle,
  Copy,
  Download,
  FileJson,
  FolderOpen,
  Globe,
  PackageOpen,
  Play,
  Plug,
  RefreshCw,
  RotateCcw,
  Search,
  Upload,
  X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { version } from "../package.json";
import { PackBuilder } from "./pack-builder";
import "./studio-pages.css";
import { EvidencePanel } from "./evidence-panel";

const risks = {
  read: "读取",
  write: "可能写入",
  delete: "可能删除",
  unknown: "影响未知",
};
export type Operation = {
  id: string;
  method: string;
  path: string;
  summary: string;
  description: string;
  risk: keyof typeof risks;
  responseCodes?: string[];
  effect?: string;
  deprecated?: boolean;
  bodyRequired?: boolean;
  authState?: string;
  auth: string[];
  params: { name: string; location: string; required: boolean; kind: string }[];
};
export type Contract = {
  sourceSha256: string;
  title: string;
  version: string;
  format: string;
  operations: Operation[];
  warnings: string[];
};
type LabItem = {
  id: string;
  name: string;
  purpose: string;
  path: string;
  args: string[];
  tools: string[];
  installed: boolean;
};
type LabResult = {
  items: LabItem[];
  message: string;
  verified: boolean;
  detail?: string;
};
type Release = {
  current: string;
  latest: string | null;
  available: boolean;
  installed: string | null;
  previous: string | null;
  dir: string;
  gh: boolean;
  message: string;
  sha256: string | null;
};

export function Feedback({ error, text }: { error?: boolean; text: string }) {
  return text ? (
    <div
      className={error ? "notice warn" : "notice"}
      role={error ? "alert" : "status"}
    >
      {error && <AlertCircle size={16} />}
      <span>{text}</span>
    </div>
  ) : null;
}
export function CopyAction({ text, label }: { text: string; label: string }) {
  const [status, setStatus] = useState("");
  useEffect(() => setStatus(""), [text]);
  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setStatus("已复制");
    } catch {
      setStatus("manual");
    }
  }
  return (
    <>
      <button className="action" onClick={copy}>
        <Copy size={15} />
        {status === "已复制" ? status : label}
      </button>
      {status === "manual" && (
        <label className="sp-manual">
          剪贴板不可用，请选中并复制下方内容
          <textarea
            readOnly
            onFocus={(e) => e.currentTarget.select()}
            value={text}
          />
        </label>
      )}
    </>
  );
}

export function ConfirmAction({
  title,
  description,
  accept,
  close,
  run,
}: {
  title: string;
  description: string;
  accept: string;
  close: () => void;
  run: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  return (
    <dialog ref={dialog} onCancel={close} aria-labelledby="sp-confirm">
      <div className="panel-heading">
        <h2 id="sp-confirm">{title}</h2>
        <button aria-label="关闭" className="icon-button" onClick={close}>
          <X size={16} />
        </button>
      </div>
      <p>{description}</p>
      <div className="buttons dialog-buttons">
        <button className="action" autoFocus onClick={close}>
          取消
        </button>
        <button
          className="primary"
          onClick={() => {
            close();
            run();
          }}
        >
          {accept}
        </button>
      </div>
    </dialog>
  );
}

type SavePack = (result: PackPreview) => void;
function ContractView({ doc, saved }: { doc: Contract; saved: SavePack }) {
  const [building, setBuilding] = useState(false);
  const [query, setQuery] = useState("");
  const [risk, setRisk] = useState("");
  const filtered = doc.operations.filter(
    (op) =>
      (!risk || risk === op.risk) &&
      [
        op.id,
        op.path,
        op.summary,
        op.method,
        op.description,
        ...op.params.map((x) => x.name),
      ]
        .join(" ")
        .toLowerCase()
        .includes(query.trim().toLowerCase()),
  );
  if (building) return <PackBuilder doc={doc} saved={saved} close={() => setBuilding(false)} />;
  const json = JSON.stringify(doc, null, 2);
  function download() {
    const url = URL.createObjectURL(
      new Blob([json], { type: "application/json" }),
    );
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = "agentos-contract.json";
    anchor.click();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  }
  return (
    <section className="panel sp-card">
      <header className="panel-heading">
        <div>
          <h2>{doc.title || "接口清单"}</h2>
          <p>
            {[doc.format, doc.version].filter(Boolean).join(" · ")} · 共{" "}
            {doc.operations.length} 个操作
          </p>
        </div>
        <div className="buttons">
          <button className="primary" onClick={() => setBuilding(true)}>
            <PackageOpen size={15} />
            生成业务工具包
          </button>
          <CopyAction text={json} label="复制清单" />
          <button className="action" onClick={download}>
            <Download size={15} />
            导出 JSON
          </button>
        </div>
      </header>
      {doc.warnings.length > 0 && (
        <details className="sp-warnings">
          <summary>{doc.warnings.length} 条解析提示</summary>
          {doc.warnings.map((v, i) => (
            <p key={i}>{v}</p>
          ))}
        </details>
      )}
      <div className="sp-input">
        <label>
          <Search size={16} />
          <input
            type="search"
            value={query}
            placeholder="搜索操作、路径或参数"
            aria-label="搜索操作"
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
        <select
          value={risk}
          aria-label="按影响筛选"
          onChange={(e) => setRisk(e.target.value)}
        >
          <option value="">全部影响</option>
          {Object.entries(risks).map(([k, v]) => (
            <option key={k} value={k}>
              {v}
            </option>
          ))}
        </select>
      </div>
      <p>
        影响根据描述推断，鉴权以实际服务为准。展开操作查看参数和响应状态码。
      </p>
      {filtered.map((op) => (
        <details className="sp-op" data-risk={op.risk} key={op.id}>
          <summary>
            <code>{op.method}</code>
            <span>
              {op.path}
              <small>
                {op.deprecated && "已弃用 · "}
                {op.summary || op.id}
              </small>
            </span>
            <span className={"pill " + (op.risk === "read" ? "" : "warn")}>
              {risks[op.risk] || risks.unknown}
            </span>
          </summary>
          <div className="sp-info">
            <p>操作标识　{op.id || "未声明"}</p>
            <p>
              鉴权要求　
              {op.authState === "none"
                ? "文档声明无需鉴权"
                : op.auth.join(" 或 ") || "未声明"}
            </p>
            <p>响应状态码　{op.responseCodes?.join("、") || "未声明"}</p>
            {op.effect && <p>预计影响　{op.effect}</p>}
            {op.bodyRequired && <p>请求体必填</p>}
            {op.description && <p>{op.description}</p>}
            {op.params.length ? (
              <table>
                <thead>
                  <tr>
                    <th>参数</th>
                    <th>位置</th>
                    <th>类型</th>
                    <th>必填</th>
                  </tr>
                </thead>
                <tbody>
                  {op.params.map((p, i) => (
                    <tr key={i}>
                      <td>{p.name}</td>
                      <td>{p.location}</td>
                      <td>{p.kind}</td>
                      <td>{p.required ? "是" : "否"}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            ) : (
              <p>未列出参数</p>
            )}
          </div>
        </details>
      ))}
      {!filtered.length && (
        <p role="status">
          {doc.operations.length
            ? "没有匹配的操作。请更换关键词或筛选条件。"
            : "描述中没有识别到操作。"}
        </p>
      )}
    </section>
  );
}

function ImportPanel({ saved }: { saved: SavePack }) {
  const [url, setUrl] = useState("");
  const [pasted, setPasted] = useState("");
  const pastePanel = useRef<HTMLDetailsElement>(null);
  const [doc, setDoc] = useState<Contract | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const file = useRef<HTMLInputElement>(null);
  async function read(local?: File | string) {
    setBusy(true);
    setError("");
    setDoc(null);
    try {
      let input = url.trim();
      if (local !== undefined) {
        if (
          (typeof local === "string" ? new Blob([local]).size : local.size) >
          2 * 1024 * 1024
        )
          throw Error("内容超过 2 MiB，请缩小描述文件。");
        setUrl("");
        input = (typeof local === "string" ? local : await local.text()).trim();
        if (!input.startsWith("{"))
          throw Error("请提供包含 OpenAPI 对象的 JSON 文本。");
      } else {
        let parsed;
        try {
          parsed = new URL(input);
        } catch {
          throw Error("请输入完整的 HTTPS 地址。");
        }
        if (
          parsed.protocol !== "https:" ||
          !/^https:\/\//i.test(input) ||
          /[?#]/.test(input) ||
          parsed.username ||
          parsed.password ||
          /^https:\/\/[^/]*@/i.test(input)
        )
          throw Error("仅支持公开 HTTPS 地址，请移除凭据、查询参数和片段。");
      }
      const next = await invoke<Contract>("discover_api", { input });
      setPasted("");
      if (pastePanel.current) pastePanel.current.open = false;
      setDoc(next);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <section className="panel sp-card">
        <header className="panel-heading">
          <div>
            <h2>导入 OpenAPI</h2>
            <p>使用已脱敏的 JSON 文件，最大 2 MiB。</p>
          </div>
          <input
            hidden
            type="file"
            accept=".json,application/json"
            ref={file}
            onChange={(e) => {
              const f = e.target.files?.[0];
              e.target.value = "";
              if (f) void read(f);
            }}
          />
          <button
            disabled={busy}
            className="primary"
            onClick={() => file.current?.click()}
          >
            <Upload size={16} />
            选择文件
          </button>
        </header>
        <form
          className="sp-input"
          onSubmit={(e) => {
            e.preventDefault();
            if (!busy && url.trim()) void read();
          }}
        >
          <label>
            <Globe size={16} />
            <input
              aria-label="公开描述地址"
              placeholder="https://…/openapi.json"
              disabled={busy}
              value={url}
              onChange={(e) => {
                setUrl(e.target.value);
                setError("");
              }}
            />
          </label>
          <button className="action" disabled={busy || !url.trim()}>
            读取地址
          </button>
        </form>
        <p>也可读取公开的 HTTPS 描述地址。请勿填入凭据、查询参数或片段。</p>
        <details ref={pastePanel} className="sp-paste">
          <summary>粘贴 JSON 文本</summary>
          <textarea
            aria-label="OpenAPI JSON 文本"
            disabled={busy}
            spellCheck={false}
            autoComplete="off"
            placeholder="粘贴已脱敏的 OpenAPI JSON，最大 2 MiB"
            value={pasted}
            onChange={(e) => {
              setPasted(e.target.value);
              setError("");
            }}
          />
          <div className="buttons">
            <button
              className="primary"
              disabled={busy || !pasted.trim()}
              onClick={() => void read(pasted)}
            >
              解析文本
            </button>
            <button
              className="action"
              disabled={busy || !pasted}
              onClick={() => {
                setPasted("");
                setError("");
              }}
            >
              清空
            </button>
          </div>
        </details>
        <Feedback error={!!error} text={busy ? "正在解析描述…" : error} />
      </section>
      {doc ? (
        <ContractView doc={doc} saved={saved} />
      ) : (
        !busy &&
        !error && (
          <div className="sp-empty">
            <FileJson size={29} strokeWidth={1.5} />
            <h3>等待导入接口描述</h3>
            <p>导入后可搜索操作、核对参数和鉴权要求，并导出接口清单。</p>
          </div>
        )
      )}
    </>
  );
}

function LabPanel() {
  const [items, setItems] = useState<LabItem[]>([]);
  const [results, setResults] = useState<Record<string, LabResult>>({});
  const [busy, setBusy] = useState("");
  const [confirm, setConfirm] = useState(false);
  const [error, setError] = useState("");
  async function run(action: "status" | "test" | "trial", id = "") {
    const key = id || action;
    setError("");
    setBusy(key);
    if (action === "status") {
      setItems([]);
      setResults({});
    } else
      setResults((old) =>
        Object.fromEntries(Object.entries(old).filter(([k]) => k !== key)),
      );
    try {
      const result = await invoke<LabResult>("lab_center", { action, id });
      setItems(result.items);
      setResults((old) => ({
        ...Object.fromEntries(
          Object.entries(old).filter(
            ([name]) =>
              name === "status" ||
              name === "trial" ||
              result.items.some((item) => item.id === name && item.installed),
          ),
        ),
        [key]: result,
      }));
    } catch (e) {
      if (action === "test") {
        setResults((old) => ({
          ...old,
          [key]: { items: [], message: String(e), verified: false },
        }));
        return;
      }
      setError(
        action === "trial"
          ? "业务核验未取得完整回执。请先核对运行记录，系统不会自动重试。" +
              String(e)
          : String(e),
      );
    } finally {
      setBusy("");
    }
  }
  useEffect(() => {
    void run("status");
  }, []);
  function feedback(key: string) {
    const result = results[key];
    if (!result) return null;
    const unknown = /UNKNOWN|结果未知/i.test(result.message);
    const heading = unknown
      ? "结果未知，请先核对回执。"
      : !result.verified
        ? "未通过核验。"
        : key === "trial"
          ? ""
          : "MCP 连接已核验。";
    return (
      <>
        <Feedback
          text={heading + result.message}
          error={unknown || !result.verified}
        />
        {result.detail && (
          <details>
            <summary>查看核验详情</summary>
            <pre>{result.detail}</pre>
          </details>
        )}
      </>
    );
  }
  return (
    <>
      <div className="panel-heading sp-bar">
        <p>通过 stdio 调用随包工具。连接测试只核对 MCP 交互。</p>
        <button
          className="action"
          disabled={!!busy}
          onClick={() => void run("status")}
        >
          <RefreshCw size={15} />
          刷新
        </button>
      </div>
      <Feedback
        error={!!error}
        text={busy === "status" ? "正在检查工具…" : error}
      />
      {results.status && !items.length && (
        <Feedback text={results.status.message || "没有找到随包工具。"} error />
      )}
      <section className="panel sp-card">
        <header className="panel-heading">
          <div>
            <h2>Gitea 业务核验</h2>
            <p>
              仅在临时实例中写入合成数据，与导入的系统无关。需要 Git
              和安装在标准目录的 Node.js 24。
            </p>
          </div>
          <button
            className="primary"
            disabled={!!busy || !results.status}
            onClick={() => setConfirm(true)}
          >
            <Play size={15} />
            {busy === "trial" ? "核验中…" : "运行核验"}
          </button>
        </header>
        {feedback("trial")}
      </section>
      {items.map((item) => {
        const config = JSON.stringify(
          {
            mcpServers: { [item.id]: { command: item.path, args: item.args } },
          },
          null,
          2,
        );
        return (
          <section className="panel sp-card" key={item.id}>
            <header className="panel-heading">
              <div>
                <h2>{item.name}</h2>
                <p>{item.purpose}</p>
              </div>
              <button
                className="action"
                disabled={!!busy || !item.installed}
                onClick={() => void run("test", item.id)}
              >
                <Plug size={15} />
                {busy === item.id ? "测试中…" : "测试连接"}
              </button>
            </header>
            <div className="path-row">
              <code>{item.path || "路径未知"}</code>
              <span className="format">
                {item.installed ? "已安装" : "未安装"}
              </span>
            </div>
            {item.installed &&
              (feedback(item.id) || (!busy && <p>尚未测试 MCP 连接</p>))}
            <details>
              <summary>调用说明与配置 · {item.tools.length} 个工具</summary>
              <p>
                将此条目合并到支持 JSON 的 MCP
                客户端配置，保留已有设置。重载后用 tools/list 查看参数，再通过
                tools/call 按名称调用。
              </p>
              <pre>{item.tools.join("\n") || "未提供工具名称"}</pre>
              <pre>{config}</pre>
              <CopyAction text={config} label="复制配置" />
            </details>
          </section>
        );
      })}
      {confirm && (
        <ConfirmAction
          title="在本机运行 Gitea 核验？"
          description="首次运行需要联网下载 Gitea。核验会在本机临时隔离实例中写入合成数据，预计约 1 分钟。请保持窗口打开。"
          accept="确认运行"
          close={() => setConfirm(false)}
          run={() => void run("trial")}
        />
      )}
    </>
  );
}

type PackTool = {
  name: string;
  description: string;
  inputSchema: {
    properties: Record<string, { type: string; description: string }>;
    required: string[];
  };
};
type ApiTool = PackTool & { method: string; path: string; auth: boolean };
type ObservedTool = PackTool & { write: boolean; stepCount: number };

export type PackPreview = {
  file: string;
  digest: string;
  config: object | null;
  pack: {
    title: string;
    version: string;
    origin: string;
  } & (
    | { schema: "agentos.business.v1"; spec_sha256: string; tools: ApiTool[] }
    | { schema: "agentos.observed.v1"; evidence_sha256: string; loginStepCount: number; tools: ObservedTool[] }
  );
};

function mayWrite(tool: ApiTool | ObservedTool) {
  return "write" in tool ? tool.write : tool.method !== "GET";
}

function PackDetails({ preview }: { preview: PackPreview }) {
  const { pack, digest, config } = preview;
  const observed = pack.schema === "agentos.observed.v1";
  const writes = pack.tools.filter(mayWrite).length;
  const json = JSON.stringify(config, null, 2);
  return (
    <>
      <section className="panel sp-card">
        <header className="panel-heading">
          <div>
            <h2>{pack.title || "业务工具包"}</h2>
            <p>版本 {pack.version || "未标明"} · {pack.tools.length} 个工具 · {writes} 个可能写入</p>
          </div>
          <span className="pill">只读预览 · 未测试连接</span>
        </header>
        {observed && (
          <p>此包由页面观察生成，无需接口文档。工具按控件的角色和名称操作，另有 {pack.loginStepCount} 个登录步骤。</p>
        )}
        <p>服务地址　<code>{pack.origin}</code></p>
        {writes > 0 && (
          <p>写入工具默认只预览，明确传入 <code>_execute=true</code> 才会提交。结果未知时，先按业务操作号 <code>_operation</code> 核对回执，避免重复提交。</p>
        )}
        <details>
          <summary>查看 SHA-256 摘要</summary>
          <p>本机工具包　<code>{digest}</code></p>
          {observed
            ? <p>观察证据（包内声明，未核验原件）　<code>{pack.evidence_sha256}</code></p>
            : <p>接口描述（包内声明）　<code>{pack.spec_sha256}</code></p>}
        </details>
        {pack.tools.map((tool: ApiTool | ObservedTool) => {
          const { properties, required } = tool.inputSchema;
          const fields = Object.entries(properties);
          const write = mayWrite(tool);
          return (
            <details className="sp-op" key={tool.name}>
              <summary>
                <code>{"stepCount" in tool ? tool.stepCount + " 步" : tool.method}</code>
                <span>
                  {tool.name}
                  <small>{"stepCount" in tool ? "页面控件" : tool.path + " · " + (tool.auth ? "需要认证" : "不发送认证")} · {fields.length} 个入参</small>
                </span>
                <span className={write ? "pill warn" : "pill"}>{write ? "可能写入" : "读取"}</span>
              </summary>
              <div className="sp-info">
                <p>{tool.description || "未提供工具说明"}</p>
                {fields.length ? (
                  <table>
                    <thead><tr><th>入参</th><th>类型</th><th>说明</th><th>必填</th></tr></thead>
                    <tbody>
                      {fields.map(([name, field]) => (
                        <tr key={name}>
                          <td><code>{name}</code></td>
                          <td>{field.type}</td>
                          <td>{field.description || "—"}</td>
                          <td>{required.includes(name) ? "是" : "否"}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                ) : <p>无入参</p>}
              </div>
            </details>
          );
        })}
      </section>
      <section className="panel sp-card">
        <header className="panel-heading">
          <div><h2>本机 MCP 启动配置</h2></div>
          {config && <CopyAction text={json} label="复制 MCP 配置" />}
        </header>
        {observed && (
          <>
            <p>启动本机隔离实例，确认地址与上方一致。本机需安装 Node.js 22 或更高版本，以及 Chrome 或 Edge。</p>
            <p>仅用隔离试验账号登录。请通过环境变量 <code>AGENTOS_WEB_USER</code> 和 <code>AGENTOS_WEB_PASSWORD</code> 向 MCP 进程提供账号和密码，勿写入工具包或配置。</p>
          </>
        )}
        {config ? (
          <>
            {!observed && <p>先启动本机隔离业务实例或 SSH 隧道，核对上方服务地址。需要认证时，请让 MCP 进程通过环境变量 <code>AGENTOS_BUSINESS_TOKEN</code> 读取凭据。</p>}
            <p>手动合并到支持 JSON 的客户端配置中。启动时会核对工具包摘要，文件变更后请重新预览并复制。</p>
            <details>
              <summary>查看 JSON 配置</summary>
              <pre>{json}</pre>
            </details>
          </>
        ) : (
          <Feedback error text="未找到 AgentOS-Business.exe 或文件校验失败。请重新解压完整客户端，再预览工具包。" />
        )}
      </section>
    </>
  );
}

function BusinessPackPanel({ generated }: { generated: PackPreview | null }) {
  const [path, setPath] = useState("");
  const [preview, setPreview] = useState<PackPreview | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (generated) {
      setPath(generated.file);
      setPreview(generated);
      setError("");
    }
  }, [generated]);
  function edit(next: string) {
    setPath(next);
    setPreview(null);
    setError("");
  }
  async function read(choose: boolean) {
    setBusy(true);
    setError("");
    try {
      const file = choose ? await invoke<string | null>("choose_business_pack") : path.trim();
      if (!file) return;
      edit(file);
      const result = await invoke<PackPreview>("preview_business_pack", { path: file });
      setPath(result.file);
      setPreview(result);
    } catch (e) {
      setPreview(null);
      setError(typeof e === "string" ? e : "读取失败，请检查工具包文件和本机组件。");
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="sp-business" aria-busy={busy}>
      <section className="panel sp-card">
        <header className="panel-heading">
          <div>
            <h2>预览业务工具包</h2>
            <p>选择由接口描述或页面观察生成的本机 JSON 文件，最大 8 MiB。这里只读取工具包，不自动录制页面、执行工具或修改客户端配置。</p>
          </div>
          <button className="primary" disabled={busy} onClick={() => void read(true)}>
            <FolderOpen size={16} />选择工具包
          </button>
        </header>
        <form className="sp-input" onSubmit={(event) => {
          event.preventDefault();
          if (!busy && path.trim()) void read(false);
        }}>
          <label>
            <FileJson size={16} />
            <input
              aria-label="业务工具包路径"
              placeholder="输入本机 JSON 文件的完整路径"
              value={path}
              autoComplete="off"
              spellCheck={false}
              disabled={busy}
              onChange={(event) => edit(event.target.value)}
            />
          </label>
          <button className="action" disabled={busy || !path.trim()}>读取工具包</button>
          {path && <button type="button" className="link-button" disabled={busy} onClick={() => edit("")}>清空路径</button>}
        </form>
        <Feedback error={!!error} text={busy ? "正在读取工具包…" : error} />
        {preview && preview === generated && <Feedback text="已生成新文件，读回的工具包摘要与生成时一致。" />}
      </section>
      {preview && !busy && <PackDetails preview={preview} />}
    </div>
  );
}

export function DiscoveryPage() {
  const [generated, setGenerated] = useState<PackPreview | null>(null);
  const [tab, setTab] = useState<"api" | "lab" | "pack" | "review">("api");
  const [opened, setOpened] = useState(false);
  return (
    <div className="studio-extra discovery">
      <header className="page-head">
        <div>
          <h1>系统发现</h1>
          <p>读取接口描述或业务工具包，了解可用操作、参数和影响。预览时不会发起业务请求。</p>
        </div>
        <div className="segments" role="group" aria-label="发现方式">
          <button aria-pressed={tab === "api"} onClick={() => setTab("api")}>
            接口清单
          </button>
          <button aria-pressed={tab === "pack"} onClick={() => setTab("pack")}>
            业务工具包
          </button>
          <button aria-pressed={tab === "review"} onClick={() => setTab("review")}>发现与核验</button>
          <button
            aria-pressed={tab === "lab"}
            onClick={() => {
              setOpened(true);
              setTab("lab");
            }}
          >
            MCP 工具
          </button>
        </div>
      </header>
      {tab === "review" && <EvidencePanel />}
      <div hidden={tab !== "api"}>
        <ImportPanel saved={(result) => {
          setGenerated(result);
          setTab("pack");
          window.scrollTo(0, 0);
        }} />
      </div>
      <div hidden={tab !== "pack"}>
        <BusinessPackPanel generated={generated} />
      </div>
      {opened && (
        <div hidden={tab !== "lab"}>
          <LabPanel />
        </div>
      )}
    </div>
  );
}

type UpdateAction = "status" | "check" | "install" | "rollback" | "open";
const pending: Record<UpdateAction, string> = {
  status: "正在读取本机版本…",
  check: "正在检查 GitHub 稳定版…",
  install: "正在下载并校验安装包，完成后会打开新窗口…",
  rollback: "正在启动上一版…",
  open: "正在打开版本目录…",
};
export function ReleasePage() {
  const [release, setRelease] = useState<Release | null>(null);
  const [busy, setBusy] = useState<UpdateAction | null>(null);
  const [confirm, setConfirm] = useState<"install" | "rollback" | null>(null);
  const [error, setError] = useState("");
  const [checked, setChecked] = useState(false);
  async function run(action: UpdateAction) {
    setError("");
    setBusy(action);
    if (action !== "open") setChecked(false);
    try {
      const result = await invoke<Release>("studio_update", { action });
      setRelease((old) =>
        action === "open" && old ? { ...old, message: result.message } : result,
      );
      if (action === "check") setChecked(true);
    } catch (e) {
      if (action === "status") setRelease(null);
      setError(String(e));
    } finally {
      setBusy(null);
    }
  }
  useEffect(() => {
    void run("status");
  }, []);
  const canInstall = checked && release?.available && !!release.latest;
  return (
    <div className="studio-extra releases">
      <header className="page-head">
        <div>
          <h1>版本更新</h1>
          <p>按需检查 GitHub 稳定版。新版单独安装，保留当前程序。</p>
        </div>
        <button
          className="action"
          disabled={!!busy}
          onClick={() => void run("status")}
        >
          <RefreshCw size={16} />
          刷新本机状态
        </button>
      </header>
      <section className="panel sp-card">
        <header className="panel-heading">
          <div className="service-title">
            <span className="client-icon large">
              <PackageOpen size={23} />
            </span>
            <div>
              <h2>Studio {release?.current || version}</h2>
              <p>当前窗口</p>
            </div>
          </div>
          <button
            className={canInstall ? "action" : "primary"}
            disabled={!!busy || !release?.gh}
            onClick={() => void run("check")}
          >
            <RefreshCw size={16} />
            检查更新
          </button>
        </header>
        <dl className="connection-summary">
          <div>
            <dt>最新稳定版</dt>
            <dd>{checked ? release?.latest || "未找到" : "尚未检查"}</dd>
          </div>
          <div>
            <dt>更新器已安装</dt>
            <dd>{release?.installed || "暂无"}</dd>
          </div>
          <div>
            <dt>可回退版本</dt>
            <dd>{release?.previous || "暂无"}</dd>
          </div>
        </dl>
        <Feedback
          error={!!error}
          text={busy ? pending[busy] : error || release?.message || ""}
        />
        <div className="buttons">
          <button
            className={canInstall ? "primary" : "action"}
            disabled={!!busy || !canInstall}
            onClick={() => setConfirm("install")}
          >
            <Download size={16} />
            下载校验并启动
          </button>
          <button
            className="action"
            disabled={!!busy || !release?.previous}
            onClick={() => setConfirm("rollback")}
          >
            <RotateCcw size={16} />
            启动上一版
          </button>
        </div>
        {release?.sha256 && (
          <details>
            <summary>安装包 SHA-256</summary>
            <pre>{release.sha256}</pre>
          </details>
        )}
      </section>
      <section className="panel sp-card">
        <header className="panel-heading">
          <h2>更新环境</h2>
          <span className="pill">
            GitHub CLI ·{" "}
            {release ? (release.gh ? "已找到" : "未找到") : "待检查"}
          </span>
        </header>
        <p>
          {release && !release.gh
            ? "请将 GitHub CLI 安装到标准目录 C:\\Program Files\\GitHub CLI，再刷新本机状态。"
            : "检查和下载需要 GitHub CLI 已登录，且账号有仓库读取权限。可在终端运行 gh auth status 核对登录状态。"}
        </p>
        <h3 className="sp-current-path">当前窗口的程序目录</h3>
        <div className="path-row">
          <code>{release?.dir || "尚未读取程序目录"}</code>
          <button
            className="action"
            disabled={!!busy || !release?.dir}
            onClick={() => void run("open")}
          >
            <FolderOpen size={16} />
            打开目录
          </button>
        </div>
        <h3>如何回到原版本？</h3>
        <p>
          直接切回原窗口，或重新打开原目录中的程序。手动解压的 0.2.8
          需从原目录启动。「启动上一版」仅适用于更新器已验证的旧版本。
        </p>
      </section>
      {confirm && (
        <ConfirmAction
          title={
            confirm === "install"
              ? "安装并启动 Studio " + release?.latest + "？"
              : "启动 Studio " + release?.previous + "？"
          }
          description={
            confirm === "install"
              ? "将从 GitHub 下载并校验安装包，安装到独立目录后打开新版。当前窗口保持打开。"
              : "将打开已验证的上一版，当前窗口保持打开。不会恢复或更改你的配置。"
          }
          accept={confirm === "install" ? "确认安装" : "确认启动"}
          close={() => setConfirm(null)}
          run={() => void run(confirm)}
        />
      )}
    </div>
  );
}
