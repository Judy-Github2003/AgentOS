import { invoke } from "@tauri-apps/api/core";
import {
  BookOpen,
  ChevronRight,
  Download,
  FileText,
  Link2,
  Plug,
  RefreshCw,
  Search,
  ShieldCheck,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { ConfirmAction, CopyAction, Feedback } from "./studio-pages";
import "./notion.css";

type Source = "local" | "notion";
type Skill = {
  id: string;
  name: string;
  description: string;
  version: string;
  plugin: string;
  enabled: boolean;
  source: Source;
};
type Detail = Pick<Skill, "id" | "version"> & { markdown: string };
type Snapshot = {
  configured: boolean;
  blocked: boolean;
  lastSync: string | null;
  lastTest: string | null;
  items: Skill[];
  message: string;
  mcpPath: string;
  mcpInstalled: boolean;
  detail?: Detail;
};
const pending = {
  status: "正在读取本机状态…",
  connect: "正在验证并保存连接…",
  test: "正在测试已保存的连接…",
  sync: "正在增量同步技能…",
  disconnect: "正在清除本机连接和缓存…",
  enable: "正在更新读取权限…",
  detail: "正在读取技能正文…",
};
type Action = keyof typeof pending;
const links = {
  portal: "https://app.notion.com/developers/connections",
  guide: "https://www.notion.com/help/create-and-manage-skills",
};

function timestamp(raw: string | null) {
  if (!raw) return "暂无";
  const time = /^\d{10,13}$/.test(raw)
    ? new Date(Number(raw) * (raw.length === 10 ? 1000 : 1))
    : new Date(raw);
  return Number.isNaN(time.getTime())
    ? raw
    : time.toLocaleString("zh-CN", { hour12: false });
}

function safeMessage(message: string, token?: string) {
  const safe = token ? message.replaceAll(token, "[已隐藏]") : message;
  return safe.replace(/\b(?:ntn_|secret_)[\w.-]+/gi, "[已隐藏]");
}

function ConnectionForm({
  busy,
  configured,
  save,
  cancel,
}: {
  busy: boolean;
  configured: boolean;
  save: (token: string) => void;
  cancel: () => void;
}) {
  // Keep the credential out of React state. Unmount the field when the user leaves this page.
  const field = useRef<HTMLInputElement>(null);
  const [ready, setReady] = useState(false);
  const [confirm, setConfirm] = useState(false);
  function submit() {
    const el = field.current;
    if (!el || busy || !el.value.trim()) return;
    const token = el.value.trim();
    el.value = "";
    setReady(false);
    save(token);
  }
  return (
    <div className="nt-form">
      <h3>{configured ? "更换 Notion 连接" : "连接 Notion"}</h3>
      <p>
        在 Notion
        开发者门户创建内部连接，授予目标技能库的读取权限。已有专用连接可直接使用。令牌也可以通过本机命令行安全导入。
      </p>
      <div className="nt-links">
        <CopyAction text={links.portal} label="复制开发者门户链接" />
        <CopyAction text={links.guide} label="复制技能指南链接" />
      </div>
      <form
        autoComplete="off"
        onSubmit={(e) => {
          e.preventDefault();
          if (ready && !busy) {
            if (configured) setConfirm(true);
            else submit();
          }
        }}
      >
        <label className="nt-token">
          <Link2 size={17} aria-hidden="true" />
          <input
            type="password"
            aria-label="Notion 令牌"
            placeholder="粘贴 Notion 令牌"
            autoComplete="new-password"
            disabled={busy}
            ref={field}
            spellCheck={false}
            autoCapitalize="none"
            onChange={(e) => setReady(Boolean(e.target.value.trim()))}
          />
        </label>
        <button type="submit" className="primary" disabled={busy || !ready}>
          <ShieldCheck size={16} />
          保存并验证
        </button>
        {configured && (
          <button
            type="button"
            className="action"
            onClick={cancel}
            disabled={busy}
          >
            取消
          </button>
        )}
      </form>
      <p>
        验证通过后由 Windows
        加密保存令牌。也支持个人访问令牌，其访问范围随账号权限变化。
      </p>
      {confirm && (
        <ConfirmAction
          title="替换本机连接？"
          description="更换账号时会清除原有的技能缓存和 MCP 读取授权。验证通过后请重新同步。"
          accept="确认更换"
          close={() => setConfirm(false)}
          run={submit}
        />
      )}
    </div>
  );
}

function McpConfig({ data }: { data: Snapshot }) {
  const [manage, setManage] = useState(false);
  const available = Boolean(data.mcpInstalled && data.mcpPath);
  const config = JSON.stringify(
    { mcpServers: { "notion-skills": { command: data.mcpPath, args: manage ? ["--manage"] : [] } } },
    null,
    2,
  );
  return (
    <details className="panel nt-mcp">
      <summary>
        本机 MCP 接入<span>{available ? "已找到程序" : "未找到程序"}</span>
      </summary>
      <p>只向客户端提供已授权的 Notion 缓存。内置技能不会通过此服务共享。</p>
      {available ? (
        <>
          <p>
            将以下条目合并到支持 JSON 的 MCP 客户端配置，保留其他设置。重载后用{" "}
            <code>notion_skill_search</code> 搜索，用{" "}
            <code>notion_skill_read</code> 阅读。无需填写令牌。
          </p>
          <label>
            <input type="checkbox" checked={manage} onChange={(e) => setManage(e.currentTarget.checked)} />
            允许客户端检查连接和同步技能
          </label>
          {manage && <p>额外开放 notion_status、notion_test 和 notion_sync。测试和同步会访问 Notion 并更新本机状态。AI 无法获取令牌或自行授权技能。</p>}
          <pre>{config}</pre>
          <CopyAction text={config} label="复制 MCP 配置" />
          <p>Codex 用户可将复制的配置合并到 config.toml，已有同名条目时请更新原条目。</p>
          <CopyAction
            text={'[mcp_servers.notion-skills]\ncommand = ' + JSON.stringify(data.mcpPath) + (manage ? '\nargs = ["--manage"]' : '\nargs = []')}
            label="复制 Codex 配置"
          />
        </>
      ) : (
        <p>请检查安装目录，或重新解压完整的 Studio 安装包。</p>
      )}
    </details>
  );
}

function exportMarkdown(text: string) {
  const download = document.createElement("a");
  const url = URL.createObjectURL(
    new Blob([text], { type: "text/markdown;charset=utf-8" }),
  );
  download.href = url;
  download.download = "SKILL.md";
  download.click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}

function Preview({
  skill,
  detail,
  busy,
  change,
}: {
  skill: Skill;
  detail: Detail;
  busy: boolean;
  change: () => void;
}) {
  return (
    <article className="panel nt-preview">
      <div className="panel-heading">
        <div>
          <h2>{skill.name}</h2>
          <p>
            {skill.plugin || (skill.source === "local" ? "内置技能" : "Notion")}{" "}
            · 版本 {skill.version}
          </p>
        </div>
        {skill.source === "notion" && (
          <button
            className={skill.enabled ? "action" : "primary"}
            onClick={change}
            disabled={busy}
          >
            <Plug size={15} />
            {skill.enabled ? "关闭 MCP 读取" : "允许 MCP 读取"}
          </button>
        )}
      </div>
      <p>{skill.description}</p>
      <div className="buttons">
        <CopyAction text={detail.markdown} label="复制正文" />
        <button
          className="action"
          onClick={() => exportMarkdown(detail.markdown)}
        >
          <Download size={15} />
          导出 SKILL.md
        </button>
      </div>
      <p>纯文本预览。不会运行指令或加载链接，导出仅含当前文件。</p>
      <pre tabIndex={0} aria-label="技能正文">
        {detail.markdown}
      </pre>
    </article>
  );
}

export function NotionPage({ active }: { active: boolean }) {
  const [source, setSource] = useState<Source>("notion");
  const [data, setData] = useState<Snapshot | null>(null);
  const [detail, setDetail] = useState<Detail | null>(null);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState<Action | null>(null);
  const [notice, setNotice] = useState({ error: false, text: "" });
  const [connection, setConnection] = useState<"local" | "online" | "failed">(
    "local",
  );
  const [editing, setEditing] = useState(false);
  const [confirm, setConfirm] = useState<"disconnect" | "enable" | null>(null);
  const locked = useRef(false);
  const items = data?.items ?? [];
  const remote = items.filter((s) => s.source === "notion");
  const visible = items.filter((s) => s.source === source);
  const search = query.trim().toLowerCase();
  const filtered = visible.filter((item) =>
    [item.name, item.description, item.plugin].some((v) =>
      v.toLowerCase().includes(search),
    ),
  );
  const selected = filtered.find(
    (s) => s.id === detail?.id && s.version === detail.version,
  );
  const label =
    data?.blocked
      ? "MCP 读取已暂停"
      : connection === "failed"
      ? "连接失败"
      : connection === "online"
        ? "已连接"
        : !data
          ? "状态未知"
          : !data.configured
            ? "未连接"
            : data.lastSync || remote.length
              ? "仅本机缓存"
              : "已配置，待测试";
  async function run(action: Action, skill?: Skill, token?: string) {
    if (locked.current) return;
    locked.current = true;
    setBusy(action);
    setNotice({ error: false, text: "" });
    if (action === "detail") setDetail(null);
    const network = ["connect", "sync", "test"].includes(action);
    try {
      let input: object = {};
      if (action === "connect") input = { token };
      else if (skill)
        input = {
          id: skill.id,
          version: skill.version,
          ...(action === "enable" ? { enabled: !skill.enabled } : {}),
        };
      const { detail: content, ...next } = await invoke<Snapshot>(
        "notion_center",
        { action, input },
      );
      next.message = safeMessage(next.message, token);
      setData(next);
      if (
        network ||
        action === "status" ||
        action === "disconnect" ||
        !next.configured
      )
        setConnection(network && next.configured ? "online" : "local");
      if (action === "detail") {
        if (
          !content ||
          content.id !== skill?.id ||
          content.version !== skill.version ||
          !next.items.some(
            (s) =>
              s.id === content.id &&
              s.version === content.version &&
              s.source === skill.source,
          )
        )
          throw Error("技能版本已变化，请重新选择。");
        setDetail(content);
      } else {
        if (action === "connect" || action === "disconnect") {
          setEditing(false);
          setQuery("");
        }
        if (["sync", "status", "connect", "disconnect"].includes(action))
          setDetail(null);
        if (action !== "status")
          setNotice({ error: false, text: next.message });
      }
    } catch (error) {
      if (network) setConnection("failed");
      if (action === "test" || action === "sync" || action === "enable") {
        try {
          const current = await invoke<Snapshot>("notion_center", { action: "status", input: {} });
          setData(current);
          if (current.blocked) setDetail(null);
        } catch {
          setData(null);
          setDetail(null);
        }
      }
      const message =
        typeof error === "string"
          ? error
          : error instanceof Error
            ? error.message
            : "操作未完成，请重试。";
      setNotice({
        error: true,
        text: safeMessage(message, token),
      });
    } finally {
      locked.current = false;
      setBusy(null);
    }
  }
  useEffect(() => {
    void run("status");
  }, []);
  useEffect(() => {
    if (!active) {
      setEditing(false);
      setConfirm(null);
    }
  }, [active]);

  function switchSource(next: Source) {
    if (source === next) return;
    setSource(next);
    setQuery("");
    setDetail(null);
    setEditing(false);
    setNotice({ error: false, text: "" });
  }
  const notion = source === "notion";
  return (
    <div className="notion-page">
      <header className="page-head">
        <div>
          <h1>Notion 技能库</h1>
          <p>只读同步 Notion 技能，逐项决定本机 MCP 可以读取的内容。</p>
        </div>
        <div className="segments" role="group" aria-label="技能来源">
          <button
            disabled={!!busy}
            aria-pressed={notion}
            onClick={() => switchSource("notion")}
          >
            来自 Notion
          </button>
          <button
            disabled={!!busy}
            aria-pressed={!notion}
            onClick={() => switchSource("local")}
          >
            内置技能
          </button>
        </div>
      </header>
      {!data && !busy && (
        <div className="buttons">
          <button className="action" onClick={() => void run("status")}>
            重新读取状态
          </button>
          <button className="link-button" onClick={() => setConfirm("disconnect")}>
            断开并清除缓存
          </button>
        </div>
      )}
      {data && notion && (
        <section className="panel nt-connection">
          <header className="panel-heading">
            <div className="nt-title">
              <span className="client-icon">
                <BookOpen size={20} />
              </span>
              <div>
                <div className="buttons">
                  <h2>Notion</h2>
                  <span
                    className={
                      "pill " + (data.blocked || connection === "failed" ? "warn" : "")
                    }
                  >
                    <i />
                    {label}
                  </span>
                </div>
                <p>
                  {data.configured
                    ? "上次验证 " +
                      timestamp(data.lastTest) +
                      " · 上次同步 " +
                      timestamp(data.lastSync)
                    : "连接后可将技能同步到本机。"}
                </p>
              </div>
            </div>
            {data.configured && !editing && (
              <div className="buttons">
                <button
                  className="action"
                  disabled={!!busy}
                  onClick={() => void run("test")}
                >
                  测试连接
                </button>
                <button
                  className="primary"
                  disabled={!!busy}
                  onClick={() => void run("sync")}
                >
                  <RefreshCw size={15} />
                  增量同步
                </button>
              </div>
            )}
          </header>
          {data.blocked && (
            <p>授权失效，已清除 MCP 读取权限。请恢复 Notion 连接后重新同步，再选择可供 AI 读取的技能。</p>
          )}
          {active && (!data.configured || editing) && (
            <ConnectionForm
              busy={!!busy}
              configured={data.configured}
              save={(token) => void run("connect", undefined, token)}
              cancel={() => setEditing(false)}
            />
          )}
          {data.configured && !editing && (
            <div className="nt-manage">
              <span>
                本机缓存 {remote.length} 项 · 允许 MCP 读取{" "}
                {remote.filter((s) => s.enabled).length} 项
              </span>
              <div className="buttons">
                <button
                  className="link-button"
                  disabled={!!busy}
                  onClick={() => setEditing(true)}
                >
                  更换连接
                </button>
                <button
                  className="link-button"
                  disabled={!!busy}
                  onClick={() => setConfirm("disconnect")}
                >
                  断开并清除缓存
                </button>
              </div>
            </div>
          )}
        </section>
      )}
      <Feedback
        error={notice.error}
        text={busy ? pending[busy] : notice.text}
      />
      {data && (!notion || data.configured) && (
        <>
          <div className="nt-library-head">
            <label>
              <Search size={16} aria-hidden="true" />
              <input
                type="search"
                aria-label="搜索技能"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="搜索技能名称、说明或插件"
              />
            </label>
            <span>
              {filtered.length} / {visible.length} 项
            </span>
          </div>
          <p>
            {notion
              ? "仅搜索本机缓存。技能更新后需重新授权。"
              : "内置技能仅供手动查看和导出。可将单个 SKILL.md 上传到 Notion 的技能库。"}
          </p>
          {filtered.length ? (
            <div className="nt-library">
              <section className="panel nt-options" aria-label="技能列表">
                {filtered.map((item) => (
                  <button
                    key={item.id}
                    disabled={!!busy}
                    aria-pressed={selected === item}
                    onClick={() => void run("detail", item)}
                  >
                    <span>
                      <strong>{item.name}</strong>
                      <small>{item.plugin || item.description}</small>
                      {notion && (
                        <small>
                          {item.enabled ? "已允许 MCP 读取" : "未授权 MCP"}
                        </small>
                      )}
                    </span>
                    <ChevronRight size={16} />
                  </button>
                ))}
              </section>
              {selected && detail ? (
                <Preview
                  skill={selected}
                  detail={detail}
                  busy={!!busy || data.blocked}
                  change={() =>
                    selected.enabled
                      ? void run("enable", selected)
                      : setConfirm("enable")
                  }
                />
              ) : (
                <div className="panel nt-empty">
                  <FileText size={24} strokeWidth={1.5} />
                  <p>选择一项技能，查看 SKILL.md 正文。</p>
                </div>
              )}
            </div>
          ) : (
            <div className="panel nt-empty">
              <p>
                {search
                  ? "没有匹配的技能，请更换关键词。"
                  : notion
                    ? data.lastSync
                      ? "未找到可见技能，请核对 Notion 授权范围。"
                      : "点击「增量同步」获取当前连接可见的技能。"
                    : "未找到内置技能，请核对安装包。"}
              </p>
            </div>
          )}
        </>
      )}
      {data && notion && <McpConfig data={data} />}
      {active && confirm === "disconnect" && (
        <ConfirmAction
          title="断开并清除本机缓存？"
          description="将删除此设备上的 Notion 令牌、技能缓存和读取授权。Notion 云端内容及已导出的文件会保留。"
          accept="确认断开"
          close={() => setConfirm(null)}
          run={() => void run("disconnect")}
        />
      )}
      {active && confirm === "enable" && selected && (
        <ConfirmAction
          title="允许本机 MCP 读取？"
          description={
            "接入此服务的客户端将能搜索并读取「" +
            selected.name +
            "」当前版本的正文。请先核对内容和来源。"
          }
          accept="确认允许"
          close={() => setConfirm(null)}
          run={() => void run("enable", selected)}
        />
      )}
    </div>
  );
}
