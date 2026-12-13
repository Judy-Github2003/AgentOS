param([int]$StudioPid = $env:AGENTOS_STUDIO_PID)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

function New-CheckResult([string]$Id, [string]$Status, [string]$Summary, [string]$Details) {
    [ordered]@{ id = $Id; status = $Status; summary = $Summary; details = $Details }
}

function Test-StudioWindow {
    $id = 'windows-uia'
    try {
        $studio = [Diagnostics.Process]::GetProcessById($StudioPid)
        if ($studio.ProcessName -ine 'AgentOS-Studio' -or
            $studio.SessionId -ne [Diagnostics.Process]::GetCurrentProcess().SessionId -or
            $studio.MainModule.FileVersionInfo.ProductName -cne 'AgentOS Studio') {
            return New-CheckResult $id 'check_failed' '窗口身份不匹配' '请从当前用户的 AgentOS Studio 中重新运行自检。'
        }
        $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
        $process = Get-CimInstance Win32_Process -Filter "ProcessId = $StudioPid" -OperationTimeoutSec 2
        $owner = Invoke-CimMethod -InputObject $process -MethodName GetOwnerSid -OperationTimeoutSec 2
        if ($owner.ReturnValue -ne 0 -or $owner.Sid -cne $identity.User.Value) {
            return New-CheckResult $id 'permission_required' '无法确认窗口归属' '仅检查由当前用户启动的 Studio。'
        }
        $handle = $studio.MainWindowHandle
        if ($handle -eq [IntPtr]::Zero -or $studio.MainWindowTitle -cne 'AgentOS Studio') {
            return New-CheckResult $id 'probe_unavailable' 'Studio 窗口尚未就绪' '请等主窗口加载完成后重试。'
        }

        Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
        $window = [Windows.Automation.AutomationElement]::FromHandle($handle)
        if ($window.Current.ProcessId -ne $StudioPid -or
            $window.Current.NativeWindowHandle -ne $handle.ToInt64() -or
            $window.Current.ControlType -ne [Windows.Automation.ControlType]::Window) {
            return New-CheckResult $id 'check_failed' 'UIA 未能确认 Studio 主窗口' '窗口身份发生变化，请重试。'
        }
        # Visit only immediate children. Never request names, editable values or document contents.
        $children = $window.FindAll([Windows.Automation.TreeScope]::Children, [Windows.Automation.Condition]::TrueCondition)
        $studio.Refresh()
        if ($studio.HasExited -or $studio.MainWindowHandle -ne $handle -or
            $children.Count -eq 0 -or $window.GetRuntimeId().Length -eq 0) {
            return New-CheckResult $id 'check_failed' '窗口尚未提供控件树' '请保持主窗口打开，加载完成后重试。'
        }
        return New-CheckResult $id 'ready' '已读取 Studio 主窗口' "进程与当前用户匹配。UI Automation 找到 $($children.Count) 个一级控件。"
    } catch [UnauthorizedAccessException] {
        return New-CheckResult $id 'permission_required' '无法访问当前窗口' '请确认 Studio 和检测程序使用同一用户身份。'
    } catch {
        return New-CheckResult $id 'probe_unavailable' '窗口检测不可用' '请检查 Studio 窗口、Windows 管理服务和 UI Automation 组件。'
    }
}

function Test-ManagedFrida {
    $id = 'frida'
    try {
        # Reuse the isolated Python wheel managed by the Windows installer.
        $lab = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'AgentOS-Discovery-Lab'
        $python = $null
        foreach ($version in '0.2.7','0.2.6','0.2.5','0.2.4') {
            $folder = Join-Path $lab "environment-$version\tools\frida-17.5.1"
            $candidate = Join-Path $folder 'Scripts\python.exe'
            if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                foreach ($path in $folder, (Join-Path $folder 'Scripts'), $candidate) {
                    if ((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint) {
                        return New-CheckResult $id 'check_failed' '受管环境包含重定向路径' '请通过环境与组件复验 Frida 安装。'
                    }
                }
                $python = $candidate
                break
            }
        }
        if (!$python) {
            return New-CheckResult $id 'missing' '未找到受管 Frida' '可在环境与组件中安装 Windows 版 Frida 17.5.1。'
        }

        $start = [Diagnostics.ProcessStartInfo]::new()
        $start.FileName = $python
        $start.Arguments = '-I -B -c "import frida; print(frida.__version__, frida.get_local_device().type)"'
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.RedirectStandardOutput = $true
        $start.RedirectStandardError = $true
        $probe = [Diagnostics.Process]::Start($start)
        try {
            $output = $probe.StandardOutput.ReadToEndAsync()
            $errors = $probe.StandardError.ReadToEndAsync()
            if (!$probe.WaitForExit(5000)) {
                $probe.Kill()
                return New-CheckResult $id 'probe_unavailable' 'Frida 自检超时' '本地后端在 5 秒内未完成初始化。'
            }
            if ($probe.ExitCode -ne 0 -or $output.Result.Trim() -cne '17.5.1 local') {
                return New-CheckResult $id 'check_failed' 'Frida 运行验证失败' '请检查受管 Python 环境及 Frida 17.5.1 绑定。'
            }
            return New-CheckResult $id 'ready' 'Frida 本地后端已响应' '受管 Python 已加载 Frida 17.5.1 并确认设备类型为 local。仅验证初始化。'
        } finally {
            $probe.Dispose()
        }
    } catch {
        return New-CheckResult $id 'probe_unavailable' 'Frida 检测不可用' '请检查受管环境的读取与执行权限。'
    }
}

function Get-CeFileDigest([string]$FilePath) {
    $hasher = [Security.Cryptography.SHA256]::Create()
    try {
        $stream = [IO.File]::OpenRead($FilePath)
        try {
            return [BitConverter]::ToString($hasher.ComputeHash($stream)).Replace('-', '')
        } finally { $stream.Dispose() }
    } finally { $hasher.Dispose() }
}

function Get-WindowsCeInventory {
    $id = 'cheat-engine'
    $inventory = $env:AGENTOS_CE_MODE -ceq 'inventory'
    $status = if ($inventory) { 'missing' } else { 'license_review_required' }
    try {
        $binary = (Get-Command 'cheatengine-x86_64.exe' -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
        if (!$binary) {
            $roots = @($env:ProgramFiles, [Environment]::GetFolderPath('ProgramFilesX86')) | Where-Object { $_ }
            $binary = Get-ChildItem -LiteralPath $roots -Directory -Filter 'Cheat Engine*' -ErrorAction SilentlyContinue |
                ForEach-Object { Join-Path $_.FullName 'cheatengine-x86_64.exe' } |
                Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
        }
        if (!$binary) {
            # A known download is evidence of acquisition only. Never launch the wrapper.
            $setup = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'AgentOS-Discovery-Lab\ce-027\vendor\CheatEngine77-setup.exe'
            if ($inventory -and (Test-Path -LiteralPath $setup -PathType Leaf)) {
                $item = Get-Item -LiteralPath $setup
                if (!($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -and $item.Length -eq 6881488 -and
                    (Get-CeFileDigest $setup) -eq '223ADA41C761842EE019170A16F3446CA0A50117063DE1FE45F68469F29DBDA2') {
                    return New-CheckResult $id $status '仅找到 7.7 下载器，未发现主程序' '签名方为 Plooto Inc，未确认与 CE 的关系。Studio 不运行下载器。生成的标签表可用于后续独立验证。'
                }
            }
            return New-CheckResult $id $status '常用目录未发现 Cheat Engine' '已检查 PATH 和 Program Files 中的 x64 文件。商用分发许可待审核。'
        }
        $file = [Diagnostics.FileVersionInfo]::GetVersionInfo($binary)
        $version = "$($file.FileMajorPart).$($file.FileMinorPart).$($file.FileBuildPart).$($file.FilePrivatePart)"
        $signature = (Get-AuthenticodeSignature -LiteralPath $binary).Status
        if ($inventory) { $status = 'detected' }
        return New-CheckResult $id $status '发现 Windows CE 候选文件' "文件版本 $version，签名状态 $signature。仅核对文件元数据，来源和商用分发许可待审核。"
    } catch {
        if ($inventory) { $status = 'probe_unavailable' }
        return New-CheckResult $id $status 'Windows CE 文件清单不完整' '部分元数据无法读取，来源和商用分发许可待审核。'
    }
}

function Get-CommunityPackageEvidence {
    # The reviewed .deb contains both binaries. Confirm the exact archive without installing it.
    $lab = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'AgentOS-Discovery-Lab'
    $archive = Join-Path $lab 'research-025\assets\ce-review\cheat-engine-linux_1.3.1_amd64.deb'
    $expected = '767d0688128ab022d3029b13f22151b76e8677ca76a6244efc3b287f01de0770'
    try {
        if (!(Test-Path -LiteralPath $archive -PathType Leaf)) { return '本机缺少存档，无法核验发行包' }
        $file = Get-Item -LiteralPath $archive
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint -or $file.Length -ne 5893084) {
            return '本机存档与审核样本不符'
        }
        $digest = Get-CeFileDigest $archive
        if ($digest -ine $expected) {
            return '发行包 SHA-256 不匹配'
        }
        return 'wleeaf 1.3.1 发行包哈希一致'
    } catch {
        return "本机存档无法读取，错误类型 $($_.Exception.GetType().Name)"
    }
}

if ($env:AGENTOS_CE_MODE -ceq 'inventory') {
    Get-WindowsCeInventory | ConvertTo-Json -Compress
    return
}
$communityEvidence = Get-CommunityPackageEvidence
$checks = @(
    Test-StudioWindow
    Test-ManagedFrida
    Get-WindowsCeInventory
    New-CheckResult 'ce-community' 'license_review_required' $communityEvidence '图形程序为 /usr/bin/cheatengine。需核对 Qt、Keystone 等依赖的分发许可。'
    New-CheckResult 'cescan' 'license_review_required' $communityEvidence '命令行程序为 /usr/bin/cescan。与图形程序同包，需单独核对 libcecore 等依赖的分发许可。'
)
[ordered]@{ results = $checks } | ConvertTo-Json -Depth 4 -Compress
