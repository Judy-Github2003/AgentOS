# Odoo 实验联系人 · Rust MCP

这个 stdio 服务只提供 `odoo_lab_read_contact`。输入是空对象 `{}`，服务实时查询本机 Odoo 19，确认活动联系人唯一且与已冻结记录一致后返回四个字段。

```json
{"id":6,"name":"AgentOS P0 Vendor 20261211","city":"P0 Harbor","verified":true}
```

固定目标为 `http://127.0.0.1:18069/jsonrpc`、库 `agentos_lab`、模型 `res.partner`。启动时用 `common.authenticate` 取得 UID，每次工具调用通过 `object.execute_kw` 调用只读 `search_read`。查询按精确名称取最多两条，校验唯一性、ID、名称及城市。返回取自当前响应。未知参数、其他工具名及有差异的记录均触发错误；错误文本不包含 Odoo 原始响应或凭据。HTTP 客户端禁用代理和重定向，连接超时 2 秒、请求总超时 5 秒、响应上限 64 KiB。这个工具验证联系人身份，采购供应商资质另行验证。

## 构建和运行

需要 x86-64 Linux、Rust GNU 工具链与链接器，以及运行中的专用 Odoo 实验服务、合成账号和冻结联系人。标准环境从仓库根目录执行 `cargo build --locked --manifest-path adapters/odoo-lab/Cargo.toml`。本次实测环境采用以下私有工具链布局。

```sh
labtools=/home/agentos/.local/share/agentos-discovery-lab/rust-fixture-gps3Pvzr
export CARGO_HOME="$labtools/cargo" RUSTUP_HOME="$labtools/rustup"
export CARGO_TARGET_DIR="$labtools/mcp-target"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$labtools/link/cc"
export PATH="$CARGO_HOME/bin:$PATH"
cargo build --locked --manifest-path adapters/odoo-lab/Cargo.toml
export AGENTOS_ODOO_MCP_BIN="$CARGO_TARGET_DIR/debug/agentos-odoo-lab-read"
```

由启动方提供一个服务账户所有的私有普通文件，模式可为 0600。其 JSON 对象只含字符串 `login` 和 `password`，账号应拥有合成记录的读取权限。测试用的精简文件独立保存在 Fedora 实验账号的私有目录。服务器以 `AGENTOS_ODOO_CREDENTIALS_FILE` 接收文件路径，拒绝符号链接、同组或其他用户可访问的文件、额外字段和程序参数。凭据通过文件传递。与 MCP 客户端通信的标准输出只用于协议消息。

```sh
export AGENTOS_ODOO_CREDENTIALS_FILE="$labtools/read-validation-xxTUydey/login.json"
```

把 `AGENTOS_ODOO_MCP_BIN` 的值用作 MCP 客户端的 stdio server command，显式传递 `AGENTOS_ODOO_CREDENTIALS_FILE` 环境变量。上面的文件位置是本机验收实例，重新建库后换成当前合成账号的同格式私有文件。官方 Rust SDK、reqwest 和传递依赖的具体版本见锁文件。[Cargo.lock](Cargo.lock) · [官方 Rust SDK](https://github.com/modelcontextprotocol/rust-sdk)

## 独立客户端复核

Fedora 已有官方 Python MCP SDK 1.27.1。以下示例通过它启动 Rust 服务，完成握手、列举工具、拒绝越界输入并连续测量已认证读取。调用者应从工作树根目录、在上一节的环境变量有效的同一 shell 内运行。

```sh
python3 - <<'PY'
import asyncio
import os
import time
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client
from mcp.shared.exceptions import McpError

async def main():
    name = "odoo_lab_read_contact"
    expected = {"id": 6, "name": "AgentOS P0 Vendor 20261211",
                "city": "P0 Harbor", "verified": True}
    params = StdioServerParameters(command=os.environ["AGENTOS_ODOO_MCP_BIN"],
        env={"AGENTOS_ODOO_CREDENTIALS_FILE": os.environ["AGENTOS_ODOO_CREDENTIALS_FILE"]})
    async with stdio_client(params) as pipes:
        async with ClientSession(*pipes) as session:
            await session.initialize()
            assert [t.name for t in (await session.list_tools()).tools] == [name]
            for tool, args in [(name, {"id": 7}), (name, {"url": "http://127.0.0.1:1"}),
                               ("odoo_lab_write", {})]:
                try:
                    assert (await session.call_tool(tool, args)).isError
                except McpError:
                    pass
            samples = []
            for i in range(32):
                start = time.monotonic_ns()
                response = await session.call_tool(name, {})
                assert not response.isError and response.structuredContent == expected
                if i >= 2:
                    samples.append(time.monotonic_ns() - start)
            ordered = sorted(samples)
            print({"n": len(samples), "p50_ns": ordered[14], "p95_ns": ordered[28]})
asyncio.run(main())
PY
```

## 本机实测

该 Rust 服务使用 rmcp 3.13.0、reqwest 0.13.5 和 rustc 1.100.1。真实客户端协商 MCP `2025-11-25`，只收到预期工具。`id`、`url` 均收到工具错误，未知工具收到 JSON-RPC 错误 `-32602`。测试进程还给 HTTP 代理设置了不可达的回环地址；30 次读取均成功。该验证覆盖本机 Fedora WSL2 上的专用服务。

同一会话预热 2 次，正式 30 次读取并逐次核对四个返回字段。P50 为 **16.142 ms**，P95 为 **20.573 ms**，最近秩。计时从客户端发起 MCP 调用至收到并核验响应，包含 stdio、Rust 适配器及 Odoo 请求。服务启动及一次认证位于计时窗之前。Rust cgroup 采样器以 250 ms 周期观察项目的 `odoo` 和 `db` 两个容器，每个服务各有 4 个边界覆盖采样；CPU 增量和内存采样是整个服务在包围时间窗内的计数。逐次耗时与脱敏原始计数见交付证据。[Rust MCP 测量](../../docs/discovery/evidence/rust-mcp-read.json) · [直接业务 API 对照](../../docs/discovery/evidence/official-api-read.json)
