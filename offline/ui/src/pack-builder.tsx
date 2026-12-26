import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import type { Contract, Operation, PackPreview } from "./studio-pages";

type Choice = { id: string; name: string; fields: string[]; auth: boolean };
type Field = Operation["params"][number];
const required = (p: Field) => p.required || p.location === "path";
const scalar = (op: Operation, p: Field) =>
  ["string", "integer", "boolean", "number"].includes(p.kind) &&
  (["path", "query"].includes(p.location) || (p.location === "body" && op.method !== "GET")) &&
  /^[\w.-]{1,64}$/.test(p.name) &&
  !/password|passwd|secret|token|cookie|api_?key|authorization|credential/i.test(p.name);

function blocked(op: Operation) {
  if (op.deprecated) return "已弃用";
  if (!["GET", "PUT", "PATCH", "POST"].includes(op.method)) return "暂不支持此方法";
  if (op.params.some(p => required(p) && !scalar(op, p))) return "含不支持的必填字段";
  if (op.bodyRequired && !op.params.some(p => p.location === "body" && scalar(op, p))) return "没有可用的请求体字段";
  return "";
}

export function PackBuilder({ doc, close, saved }: {
  doc: Contract; close: () => void; saved: (result: PackPreview) => void;
}) {
  const [selected, setSelected] = useState<Choice[]>([]);
  const [port, setPort] = useState("");
  const [prefix, setPrefix] = useState("");
  const [search, setSearch] = useState("");
  const [only, setOnly] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const choices = new Map(selected.map(s => [s.id, s]));
  const visible = doc.operations.filter(op =>
    (!only || choices.has(op.id)) &&
    [op.id, op.summary, op.method, op.path].join(" ").toLowerCase().includes(search.trim().toLowerCase()),
  );
  function update(s: Choice, patch: Partial<Choice>) {
    setSelected(selected.map(row => row === s ? { ...s, ...patch } : row));
    setError("");
  }
  async function generate() {
    if (busy) return;
    setError("");
    setBusy(true);
    try {
      const result = await invoke<PackPreview | null>("generate_business_pack", { request: {
        digest: doc.sourceSha256, origin: "http://127.0.0.1:" + port,
        prefix: prefix.trim(), selection: selected,
      } });
      if (result) saved(result);
    } catch (e) {
      setError(typeof e === "string" ? e : "生成未完成，请检查本机组件和目标文件。");
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="panel sp-card sp-builder">
      <header className="panel-heading">
        <div>
          <h2>生成业务工具包</h2>
          <p>{doc.title} · 最多选择 64 个操作。必填参数自动加入，写入工具默认只预览。</p>
        </div>
        <button className="action" disabled={busy} onClick={close}>返回清单</button>
      </header>
      <form onSubmit={e => { e.preventDefault(); if (selected.length) void generate(); }}>
        <fieldset disabled={busy}>
          <div className="sp-input">
            <label>http://127.0.0.1:
              <input aria-label="本机服务端口" type="number" required min={1024} max={65535}
                placeholder="端口" value={port} onChange={e => setPort(e.target.value)} />
            </label>
            <label>路径前缀
              <input aria-label="路径前缀" value={prefix} maxLength={510} placeholder="可留空"
                spellCheck={false} onChange={e => setPrefix(e.target.value)} />
            </label>
          </div>
          <p>填入本机实例或 SSH 隧道的端口。前缀会加到每条路径之前，请核对接口文档中的基础路径。</p>
          <div className="sp-build-filter">
            <input type="search" placeholder="筛选操作、方法或路径" aria-label="筛选可选操作"
              value={search} onChange={e => setSearch(e.target.value)} />
            <label><input type="checkbox" checked={only} onChange={e => setOnly(e.target.checked)} />仅看已选</label>
          </div>
          <div className="sp-build-list" aria-label="选择操作">
            {visible.map(op => {
              const choice = choices.get(op.id);
              const reason = blocked(op);
              const auth = op.authState === "required" || op.auth.length > 0;
              return (
                <div key={op.id} className="sp-build-row">
                  <label>
                    <input type="checkbox" aria-label={"选择 " + op.id} checked={!!choice}
                      disabled={!!reason || (!choice && selected.length >= 64)}
                      onChange={() => {
                        const name = /^[\w.-]{1,64}$/.test(op.id) ? op.id : "";
                        setSelected(choice ? selected.filter(s => s !== choice)
                          : [...selected, { id: op.id, name, auth, fields: [] }]);
                        setError("");
                      }} />
                    <code>{op.method} {op.path}</code>
                    <span>{op.summary || op.id}</span>
                    {reason && <small>{reason}</small>}
                  </label>
                  {choice && (
                    <div className="sp-build-choice">
                      <label>工具名
                        <input required aria-label={"工具名 " + op.id} type="text" maxLength={64}
                          pattern="[A-Za-z0-9._\x2D]+" placeholder="英文、数字、点、下划线或短横线"
                          value={choice.name} onChange={e => update(choice, { name: e.target.value })} />
                      </label>
                      <label><input type="checkbox" disabled={auth} checked={choice.auth}
                        onChange={e => update(choice, { auth: e.target.checked })} />需要认证</label>
                      {!!op.params.length && <p>选择入参 · 仅支持路径、查询和请求体中的标量字段</p>}
                      {op.params.map((p, i) => {
                        const key = p.location + "_" + p.name;
                        const supported = scalar(op, p);
                        return (
                          <label key={i}>
                            <input type="checkbox" aria-label={op.id + " " + key}
                              checked={required(p) || choice.fields.includes(key)}
                              disabled={required(p) || !supported}
                              onChange={e => update(choice, { fields: e.target.checked
                                ? [...choice.fields, key] : choice.fields.filter(k => k !== key) })} />
                            <code>{key}</code> {p.kind}
                            {required(p) ? " · 必填" : !supported ? " · 不支持" : ""}
                          </label>
                        );
                      })}
                    </div>
                  )}
                </div>
              );
            })}
            {!visible.length && <p>没有匹配的操作，请调整筛选条件。</p>}
          </div>
          <div className="sp-build-footer">
            <p>已选 {selected.length} 个操作 · 另存为新 JSON 文件，不覆盖已有文件。</p>
            <button className="primary" disabled={!selected.length || !port || busy}>
              {busy ? "正在生成…" : "另存为并预览"}
            </button>
          </div>
          {error && <p className="notice warn" role="alert">{error}</p>}
        </fieldset>
      </form>
    </section>
  );
}
