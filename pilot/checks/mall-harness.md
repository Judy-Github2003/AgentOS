# AgentOS 0.2.3 Mall Gateway 与双 Harness 验收

以下命令在 AgentOS 源码 worktree 根目录用 PowerShell 7 运行。先按部署说明启动独立的 AgentOS-Mall-Lab，确认本机后台和 H5 已就绪。需要 Node.js、可运行 app-server 的 Codex，以及上一轮交付锁定的 DeepSeek Cordis 与原生工具插件。 [隔离 Mall 部署说明](../../lab/third-party/macrozheng-mall/README.md)

## 启动与配置

将交付包中的两个 EXE 放在同一个目录。ACP 的 manifest 与冻结后的发现报告使用包内的相对布局。下面以本机交付目录为例。若解压到了其他位置，只修改开头的路径。

```powershell
$ErrorActionPreference = 'Stop'
$MallRelease = Join-Path $env:USERPROFILE 'Downloads\AgentOS-MCP-Console-0.2.3\mall'
$Gateway = Join-Path $MallRelease 'agentos-pilotd.exe'
$Manifest = Join-Path $MallRelease 'acp\manifest.json'
$LocalLab = Join-Path $env:LOCALAPPDATA 'AgentOS-Discovery-Lab'
$GatewayState = Join-Path $LocalLab 'mall-gateway'
$DshModules = Join-Path $env:LOCALAPPDATA 'AgentOS-Pilot-Build\dsh'
$Node = (Get-Command node.exe).Source
$Codex = (Get-Command codex.exe).Source
$PreviousGatewayProfile = $env:AGENTOS_GATEWAY_PROFILE
$env:AGENTOS_GATEWAY_PROFILE = 'mall-lab'

# 从私有凭据生成适配器配置。已部署的主机可沿用配置文件。
$PrivateConfig = Join-Path $GatewayState 'mall-config.json'
if (!(Test-Path -LiteralPath $PrivateConfig)) {
    $BrowserConfig = Join-Path $LocalLab 'mall-023\run\browser-credentials.json'
    $SyntheticAdmin = Get-Content -LiteralPath $BrowserConfig -Raw | ConvertFrom-Json
    New-Item -ItemType Directory -Path $GatewayState -Force | Out-Null
    [ordered]@{
        admin_base = $SyntheticAdmin.adminUrl.TrimEnd('/') + '/api/'
        store_base = $SyntheticAdmin.storefrontUrl.TrimEnd('/') + '/api/'
        admin_username = $SyntheticAdmin.adminUsername
        admin_password = $SyntheticAdmin.adminPassword
    } | ConvertTo-Json | Set-Content -LiteralPath $PrivateConfig -Encoding utf8NoBOM
    Remove-Variable SyntheticAdmin
}

& $Gateway mall-acp-install $Manifest
if ($LASTEXITCODE -ne 0) { throw 'Mall ACP 安装失败' }
& $Gateway gateway-start
if ($LASTEXITCODE -ne 0) { throw 'Mall Gateway 启动失败' }

$CodexProfile = (& $Gateway profile codex apply | ConvertFrom-Json).path
if ($LASTEXITCODE -ne 0 -or !$CodexProfile) { throw 'Codex 试点配置生成失败' }
$DeepSeekProfile = (& $Gateway profile deepseek apply | ConvertFrom-Json).path
if ($LASTEXITCODE -ne 0 -or !$DeepSeekProfile) { throw 'DeepSeek 试点配置生成失败' }
```

网关监听 http://127.0.0.1:18765/mcp。它在注册 ACP 时检查三个固定提交、同目录适配器的 SHA-256，以及冻结发现报告的 SHA-256。私有目录保存合成管理员凭据、DPAPI 凭据、试点配置和操作记录。Codex 从试点配置生成临时用户目录，网关通过 `with-host` 把认证变量交给该进程。DeepSeek Cordis 从试点文件启用明确指定 `mall-lab` 的 stdio Relay。交付文件使用按字段脱敏的回执和网关审计。

接入检查可在一套新输出目录中运行下节的两条命令，并分别加上 `--setup-only true`。该模式调用 `runtime.health` 和 `acp.list`。本机已用 Codex app-server 及 DeepSeek 官方 MCP 插件和原生执行器完成这两项检查。接入回执的 `mode` 为 `setup-only`。

## 两笔合成订单

保留上节的 PowerShell 变量。两个 Host 按顺序执行，每个 Host 分配不同的 run ID 和幂等键。验收脚本等待最终结果和操作读回一致，再验证相同输入和幂等键返回同一订单。

```powershell
& $Gateway permission codex enable
if ($LASTEXITCODE -ne 0) { throw 'Codex 写权限配置失败' }
& $Gateway permission deepseek enable
if ($LASTEXITCODE -ne 0) { throw 'DeepSeek 写权限配置失败' }

$Stamp = (Get-Date).ToUniversalTime().ToString('yyyyMMddTHHmmss')
$Suffix = [Guid]::NewGuid().ToString('N').Substring(0, 6)
$CodexRun = "MALL-CODEX-$Stamp-$Suffix"
$DeepSeekRun = "MALL-DSH-$Stamp-$Suffix"
$Evidence = Join-Path $LocalLab "mall-023\evidence\harness-$Stamp-$Suffix"
$CodexRunner = Join-Path (Get-Location).Path 'pilot\checks\mall-codex.mjs'

& $Gateway with-host codex $Node $CodexRunner --codex $Codex --profile $CodexProfile --run-id $CodexRun --idempotency-key $CodexRun --out $Evidence
if ($LASTEXITCODE -ne 0) { throw 'Codex 验收失败，请读回原操作记录' }
& $Node pilot/checks/mall-deepseek.mjs --modules $DshModules --profile $DeepSeekProfile --run-id $DeepSeekRun --idempotency-key $DeepSeekRun --out $Evidence
if ($LASTEXITCODE -ne 0) { throw 'DeepSeek 验收失败，请读回原操作记录' }

$CodexReceipt = Join-Path $Evidence "codex-$CodexRun.json"
$DeepSeekReceipt = Join-Path $Evidence "deepseek-$DeepSeekRun.json"
& $Node pilot/checks/mall-harness-evidence.mjs $CodexReceipt $DeepSeekReceipt (Join-Path $Evidence 'harness-comparison.json')
if ($LASTEXITCODE -ne 0) { throw '双 Host 证据核对失败' }
& $Gateway audit | Set-Content -LiteralPath (Join-Path $Evidence 'gateway-audit.json') -Encoding utf8NoBOM
```

收到未知结果时，用同一个 Host 和幂等键调用 `mall.operation.get` 读回阶段。`mall.operation.reconcile` 可根据本地订单回读核对未知结果。记录了已完成的结果后可用原键重放。`harness-comparison.json` 核对共享 ACP、工具 Schema 哈希和两笔不同订单，并记录调用耗时和两份回执的 SHA-256。

## 独立数据库核验

以下循环读取本轮两个 Host 的合成会员名和订单明细。它根据 Host 与幂等键定位本地操作记录，再调用 SELECT 验收器。额外字段用于精确核对。输出文件名包含 Host，重复执行时使用新的输出文件。

```powershell
foreach ($ReceiptPath in @($CodexReceipt, $DeepSeekReceipt)) {
    $Trial = Get-Content -LiteralPath $ReceiptPath -Raw | ConvertFrom-Json
    if ($Trial.mode -ne 'live' -or $Trial.state -ne 'SUCCEEDED') { throw '需要成功的业务回执' }
    $KeyBytes = [Text.Encoding]::UTF8.GetBytes($Trial.actor + [char]0 + $Trial.idempotencyKey)
    $KeyHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($KeyBytes)).ToLowerInvariant()
    $Journal = Join-Path $GatewayState "operations\operation-$KeyHash.json"
    $Operation = Get-Content -LiteralPath $Journal -Raw | ConvertFrom-Json
    $Order = $Operation.value
    if ($Operation.state -ne 'SUCCEEDED' -or $Order.order_sn -cne $Trial.orderReference) { throw '操作记录和 Harness 回执不一致' }
    $DbOutput = Join-Path $Evidence "$($Trial.actor)-database.json"
    $VerifierArgs = @(
        'pilot/checks/mall-verify.mjs',
        '--run-id', $Trial.runId, '--sku', $Order.sku, '--customer', $Order.customer_username,
        '--order-sn', $Order.order_sn, '--delivery-sn', $Order.delivery_sn,
        '--company', $Order.delivery_company, '--category', $Order.category,
        '--product-sn', $Order.product_sn, '--address-detail', $Order.address_detail,
        '--unit-price', $Order.unit_price, '--quantity', "$($Order.quantity)",
        '--pay-amount', $Order.pay_amount, '--pay-type', "$($Order.pay_type)",
        '--initial-stock', "$($Order.stock_initial)", '--out', $DbOutput
    )
    & $Node @VerifierArgs
    if ($LASTEXITCODE -ne 0) { throw 'Mall 独立数据库核验失败' }
}
$env:AGENTOS_GATEWAY_PROFILE = $PreviousGatewayProfile
```

只有对数据库中该笔订单的商品、客户、价格、数量、支付、物流、收货与库存逐项核验通过，才能将该 Host 标记为业务验收通过。 [数据库验收参数与证据范围](mall-verify.md)
