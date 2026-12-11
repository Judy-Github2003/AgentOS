"""Build the P0 evidence manifest from Git object bytes, independent of checkout line endings."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

BASE = "6524e46"
DEST = Path("docs/discovery/P1/P0_EVIDENCE_MANIFEST.md")
# Each result is an evidence-backed claim at P0. P1 execution is tracked separately.
RESULT = {
    "android-authenticated-contact": "Android 17 已登录并显示 ID 6 合成联系人、城市",
    "android-contact-screen": "实体机裁片记录名称和城市",
    "android-device-outcome": "第一轮人工确认登录页，清理手机测试壳",
    "android-device-setup": "测试机由系统 WebView 提供渲染",
    "cheat-engine-owned-page": "社区 CLI 在自有一页内存八项检查通过",
    "cold-routes": "四路各 20 次，严格正确 A/B/C/D=0/20/20/20",
    "cross-engine-followup": "Desktop 容器 exec/getppid/exit=1/7/1，Fedora 本地 PID 不可用",
    "desktop-engine-followup": "清点时容器、镜像、卷及 Compose 项目均为零",
    "frida-gum-embedded": "五轮自有进程观测成功",
    "hetero-compose-review": "三个新增 ERP 项目配置经启动前复核",
    "hetero-erpnext-compose": "ERPNext 独立项目配置已复核",
    "hetero-erpnext-independent": "官方文档 API 对照合成 BOM 的部件数量 4",
    "hetero-erpnext-vue-frozen": "Vue BOM 元件页面已冻结，树接口返回 200",
    "hetero-go-api": "总账业务 API 返回冻结的编码与名称",
    "hetero-independent": "PHP/Java/Go 三个业务键与独立来源吻合",
    "hetero-stack": "Go/Svelte 供应链与发布镜像证据已记录",
    "hetero-stopped": "四个补测项目的 18 个容器停止，9 个卷保留",
    "hetero-ui-frozen": "三个合成或官方演示记录经 UI 复读并冻结",
    "kernel-followup": "真实内核事件 111/111，帧指针构建入口/返回 9/9 对",
    "lab-containers": "核心 Odoo 与 PostgreSQL 容器身份和版本已记录",
    "loader-followup": "四线程四 ABI，基线、启用、恢复三组均通过",
    "odoo-blackbox-frozen": "新建与修改联系人后冻结 UI 观察",
    "odoo-browser-read": "同一详情页 30 次结构化热读",
    "odoo-cgroup-windows": "按业务区间记录专用容器 cgroup 计数",
    "odoo-independent": "只读 SQL 核对唯一联系人及城市",
    "odoo-ocr-read": "30 次热读均未同时正确识读两个字段",
    "official-api-read": "正式 API 热读 30 次正确",
    "procurement-bench": "采购单与附件读回含恢复，B/D 各 20 次通过",
    "procurement-official-api": "两笔单据、价税与附件摘要吻合",
    "procurement-sql-readonly": "只读事务核对两单、商品行与附件元数据",
    "procurement-ui-events": "固定业务键的 UI 采购操作和时间线",
    "procurement-ui-frozen": "两张确认采购单和附件的界面预期已冻结",
    "react-inventory": "桌面和平板实测物料一致，手机视口显示产品提示",
    "ringbuf-selftest": "自有固定标记在内核测试运行中交付一次",
    "rust-dependency-licenses": "冻结 Rust 构建依赖许可声明",
    "rust-mcp-read": "正式 MCP 客户端核对只读工具，30 次热读通过",
    "synthetic-browser": "沙箱桌面与触屏模拟的合成表单读回通过",
}
TIMES = ("captured_local", "recorded_at_utc", "observed_at_utc", "sampled_utc", "generated_utc",
         "sample_time", "checked_utc", "observed_utc", "compared_at_utc", "time_utc",
         "captured_utc", "frozen_local", "verified_utc", "timestamp_utc", "frozen_at", "observed_at")


def git(exe, *args):
    return subprocess.check_output([exe, *args], stdin=subprocess.DEVNULL)


def describe(path, data):
    name = Path(path)
    if path.startswith("docs/discovery/evidence/"):
        case = name.stem
        detail = RESULT[case]
        d = json.loads(data) if name.suffix == ".json" else {}
        when = next((d[k] for k in TIMES if isinstance(d.get(k), str)), "2026-12-11（报告日）")
        if case.startswith("android"):
            repro = "需已授权实体机和现场步骤"
        elif case == "rust-mcp-read":
            repro = "源码与官方客户端步骤齐备，需已初始化的实验实例"
        elif case == "ringbuf-selftest":
            repro = "自有样例源码可构建，需相同内核与授权"
        else:
            repro = "可复核回执，精确重跑需对应环境或外部驱动"
        return case, when, detail, repro
    if path.startswith("probes/evidence/"):
        return "自有程序自报", "2026-12-11（报告日）", "样例事件流", "有对应 Rust 源码"
    if name.suffix.lower() == ".md":
        header = next((l.lstrip("# ").strip() for l in data.decode("utf-8-sig").splitlines() if l.startswith("#")), name.name)
        return header, "见报告内日期", "研究、说明或验收汇总", "按引用回执分项核对"
    if path.startswith("adapters/odoo-lab/"):
        return "Rust 单记录 MCP", "关联 2026-12-11", "构建输入，已有 MCP 回执", "需实验库与私有凭据"
    if path.startswith("probes/"):
        return "自有探针", "关联 2026-12-11", "夹具或诊断源码", "需匹配 ABI、工具链与权限"
    if path.startswith("lab/"):
        return "独立 ERP 实验环境", "关联 2026-12-11", "部署输入", "需固定镜像、私有初始化和测试数据"
    return "原型工程与测试", "无单文件运行时刻", "基线代码、配置或测试输入", "运行条件见原型 README 与验收记录"


def render(exe):
    commit = git(exe, "rev-parse", "--verify", BASE + "^{commit}").decode().strip()
    tree = git(exe, "ls-tree", "-rz", commit).split(b"\0")
    rows = []
    for entry in filter(None, tree):
        meta, raw_path = entry.split(b"\t", 1)
        _, kind, oid = meta.split()
        if kind != b"blob":
            raise RuntimeError("Non-blob baseline entry")
        path = raw_path.decode()
        data = git(exe, "cat-file", "blob", oid.decode())
        group, when, result, reproduction = describe(path, data)
        values = (f"`{path}`", hashlib.sha256(data).hexdigest(), group, when, result, reproduction)
        rows.append("| " + " | ".join(str(x).replace("|", "\\|") for x in values) + " |")
    return "\n".join([
        "# P0 证据冻结与复用清单", "",
        f"基线提交 `{commit}`，共 {len(rows)} 个 Git blob。表中 SHA-256 按原始 blob 字节计算。"
        "独立运行本脚本可以核对版本和完整性；重建历史业务实例需要数据库、账号及相应权限。"
        "时间未单独记录的文件标注报告日或关联日。", "",
        "## P0 到 P1 的复用", "",
        "| P0 材料 | P1 使用方式 |", "| --- | --- |",
        "| 已冻结的联系人读取 MCP、Cargo.lock、协议说明 | 保留旧入口和契约，用新版本业务网关扩展。 |",
        "| Odoo 采购 UI 冻结、JSON-RPC 和只读 SQL 回执 | 用于规定业务断言与原记录保护。原采购 UI 驱动不在 Git 基线中。 |",
        "| Fedora rootless Compose 配置 | 沿用隔离惯例，Dolibarr 使用独立项目、端口、数据卷及账号。 |",
        "| 五类探针夹具与回执 | 复用明确来源的元数据与阴性对照。原始工具、驱动和私有依赖须另行满足。 |",
        "| 四路线基准、独立比较与分位数 | 作为已知同任务基线。各路线原始操作驱动的归档完整度不同。 |",
        "| Dolibarr 的 P0 客户卡 | 仅作为已知范围，P1 采购盲测独立建库并在冻结后核验。 |",
        "| 既有桌面、AT-SPI 与 MCP stdio | 旧代码留在原入口；P1 另行测试兼容和业务能力。 |",
        "", "## 原始路径与 SHA-256", "",
        "| 路径 | SHA-256 | 所属测试或材料 | 测试时间 | 测试结果或用途 | 独立复现条件 |",
        "| --- | --- | --- | --- | --- | --- |", *rows, ""
    ])


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--git", default="git")
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args()
    result = render(args.git)
    if args.check:
        if not DEST.exists() or DEST.read_text(encoding="utf-8") != result:
            raise SystemExit("P0 manifest mismatch")
    else:
        DEST.parent.mkdir(parents=True, exist_ok=True)
        DEST.write_bytes(result.encode("utf-8"))
    print(f"P0 manifest {'verified' if args.check else 'generated'}")
