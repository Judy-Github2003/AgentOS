# Mall ACP 0.2.4 可靠性验收

0.2.4 使用专用 Windows Gateway 档案 `mall-reliability-024`，固定地址为 `127.0.0.1:18766`。Mall 后台与 H5 分别使用 `127.0.0.1:18847` 和 `127.0.0.1:18848`。后端在 `AgentOS-Mall-Reliability-024` 中运行，Docker 项目为 `agentos-mall-reliability-024`。原 0.2.3 的 Gateway、数据库、实验文件和冻结报告位置各自保留。

## 准备

编译 `adapters/mall-023/Cargo.toml` 和 `pilot/gateway/Cargo.toml`，将 `agentos-pilotd.exe` 与 `agentos-mall-adapter.exe` 放在同一目录。用 `mall-package-acp.ps1 -Version 0.2.4` 将 0.2.3 已冻结的发现报告和新适配器打成 ACP。准备全新 Mall 隔离部署和凭据。在 `%LOCALAPPDATA%\AgentOS-Discovery-Lab\mall-reliability-gateway-024\mall-config.json` 保存专用合成管理员账号和 API URL。API URL 以 `/api/` 结尾。将凭据留在用户专用目录。

以下命令在源码根目录执行，提前在 PowerShell 定义 `$Gateway`、`$Manifest`、`$Codex` 和 `$DeepSeekModules` 四个实际路径。

```powershell
$env:AGENTOS_GATEWAY_PROFILE = 'mall-reliability-024'
& $Gateway mall-acp-install $Manifest
if ($LASTEXITCODE) { throw 'ACP 注册失败' }
$Service = Start-Process -FilePath $Gateway -ArgumentList 'serve' -PassThru -WindowStyle Hidden
$RunFolder = Join-Path $env:LOCALAPPDATA 'AgentOS-Discovery-Lab\mall-024-campaign'
try {
    & $Gateway gateway-start
    if ($LASTEXITCODE) { throw 'Gateway 检查失败' }
    node.exe pilot/checks/mall-campaign.mjs --gateway $Gateway --codex $Codex --modules $DeepSeekModules --out (Join-Path $RunFolder 'native-runs') --runs 10 --concurrency 2
    if ($LASTEXITCODE) { throw '请检查逐单独立验收回执' }
} finally {
    $Service.Refresh()
    if (!$Service.HasExited) { Stop-Process -InputObject $Service }
}
node.exe pilot/checks/mall-campaign-faults.mjs --gateway $Gateway --baseline (Join-Path $RunFolder 'native-runs/campaign.json') --out (Join-Path $RunFolder 'fault-runs')
```

每轮使用全新的证据目录和随机运行 ID。常规验收通过真实 Codex app-server 或 DeepSeek Cordis 官方 MCP 执行器下发操作，使用合成数据。每笔成功结果随后由独立 `mall_audit` 账号使用 SELECT 核验。故障场景使用同一 Gateway 上的认证 MCP 调用及两个定点回环代理。代理只转发到本节列出的实验端口；记录路由和结果，不保留请求正文、头部或凭据。故障控制器只启动、停止自己创建的 Gateway 进程。验证业务运行时恢复时仅重启带有专用实验项目标签的 H5 后端容器。

将首批 10 笔和扩展批次 20 笔汇总时，给 `mall-campaign-readback.mjs` 两个 `--input`，分别指定原生证据目录，并提供新的 `--out` 和 `--runs 30`。汇总会核对原生回执、账本和独立 SQL。若某笔已成功的订单缺少 SQL 文件，汇总只为同一个订单重做只读快照。

## 如何读结果

- `campaign.json` 记录每个 Host 尝试数、原生调用成功数、独立核验数、工具调用数和 P50 / P95。逐笔原生工具回执、数据库快照和检查结果留在同一目录。
- `fault-campaign.json` 记录逐故障通过情况和读回耗时。代理收到 HTTP 成功与 Mall 应用成功后才将场景标记为应答丢失。读回确认预期持久化字段后，适配器处理下一业务阶段。该次调用内的写操作没有自动重试。
- 进程终止后，`mall.operation.get` 可查看本地记录。原键重放可以读回已成功订单，或返回 `UNKNOWN`。`mall.operation.reconcile` 使用已记录的成员、SKU、地址和金额读回原订单。读取到已完成的订单时可结清记录。订单仍待付款、待发货或无法唯一识别时保留 `UNKNOWN`，不会重新执行已尝试的业务步骤。
- 独立 SQL 核验检查每个合成客户唯一订单、唯一发货事件、可核验库存变化和实验时区。数据库按秒存储订单时间，同秒事件结合适配器持久化阶段序列判断执行顺序。
- 真实版连接器与盲测证据使用相同固定提交。原厂管理端的运单号问题在冻结报告中保留。适配器的发货请求提交明确的合成运单号。

在启动故障测试前确认两个商城地址来自新建的 0.2.4 专用实验。调用真实支付、删除现有容器和数据卷均不属于验收步骤。
