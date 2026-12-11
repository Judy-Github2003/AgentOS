import React, { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
const pages = ["运行环境", "离线安装与更新", "工具与连接"];
const actions = [
  ["preflight", "检查本机"],
  ["health", "检查运行时"],
  ["start", "启动"],
  ["stop", "停止"],
  ["backup", "导出备份"],
];
function App() {
  const [page, setPage] = useState(0),
    [dir, setDir] = useState(""),
    [busy, setBusy] = useState(""),
    [output, setOutput] = useState(""),
    [error, setError] = useState(""),
    [health, setHealth] = useState<any>(null);
  async function run(action: string) {
    setBusy(action);
    setError("");
    try {
      const raw = await invoke<string>("control", { action, bundle: dir });
      let v;
      try {
        v = JSON.parse(raw);
      } catch {
        v = raw;
      }
      setOutput(typeof v === "string" ? v : JSON.stringify(v, null, 2));
      if (action === "health" || action === "start") setHealth(v.result ?? v);
      if (action === "stop") setHealth(null);
    } catch (e) {
      setError(String(e));
      setOutput("");
    } finally {
      setBusy("");
    }
  }
  useEffect(() => {
    run("status");
  }, []);
  const button = (id: string, label: string, primary = false) => (
    <button
      key={id}
      className={primary ? "primary" : "action"}
      disabled={
        !!busy || (["install", "verify", "update"].includes(id) && !dir.trim())
      }
      onClick={() => run(id)}
    >
      {busy === id ? "处理中…" : label}
    </button>
  );
  return (
    <main>
      <aside>
        <div className="brand">
          <i />
          AgentOS Studio
        </div>
        <nav>
          {pages.map((n, i) => (
            <button
              key={n}
              className={i === page ? "selected" : ""}
              onClick={() => setPage(i)}
            >
              {n}
            </button>
          ))}
        </nav>
        <footer>本机工作区</footer>
      </aside>
      <article>
        <header>
          <h1>{pages[page]}</h1>
        </header>
        {page === 0 ? (
          <>
            <section>
              <h2>Debian Core</h2>
              <p>WSL 2 · amd64</p>
              <dl>
                <div>
                  <dt>发行版</dt>
                  <dd>AgentOS-Debian</dd>
                </div>
                <div>
                  <dt>运行时版本</dt>
                  <dd>{health?.version ?? "待检查"}</dd>
                </div>
                <div>
                  <dt>SQLite</dt>
                  <dd>{health?.sqlite ?? "待检查"}</dd>
                </div>
              </dl>
              <div className="buttons">
                {actions.map(([id, t], i) => button(id, t, i === 0))}
              </div>
            </section>
          </>
        ) : page === 1 ? (
          <section>
            <h2>本地离线包</h2>
            <label htmlFor="bundle">包含 manifest.json 的目录</label>
            <input
              id="bundle"
              value={dir}
              onChange={(e) => setDir(e.target.value)}
              placeholder="D:\\AgentOS-Offline-Bundle"
            />
            <div className="buttons">
              {button("verify", "校验离线包", true)}
              {button("install", "安装 Core")}
              {button("update", "应用更新")}
              {button("rollback", "恢复上一版本")}
            </div>
          </section>
        ) : (
          <section>
            <h2>MCP 工具</h2>
            <p>通过本机 stdio 桥接读取工具和连接配置。</p>
            <div className="buttons">
              {button("tools", "读取工具", true)}
              {button("tool-health", "调用 runtime.health")}
              {button("host-config", "生成客户端配置")}
            </div>
          </section>
        )}
        <section className="result" aria-live="polite">
          <h2>操作结果</h2>
          {error ? (
            <pre className="err">{error}</pre>
          ) : (
            <pre>{output || "等待运行结果"}</pre>
          )}
        </section>
      </article>
    </main>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
