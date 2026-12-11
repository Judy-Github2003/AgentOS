$ProgressPreference = 'SilentlyContinue'

function Write-Section([string]$Name) {
    Write-Output ""
    Write-Output "=== $Name ==="
}

function Invoke-WslInventory([string[]]$Arguments) {
    Write-Output ('> wsl ' + ($Arguments -join ' '))
    & wsl.exe @Arguments 2>&1 | ForEach-Object { "$_" -replace [char]0, '' }
    Write-Output "Exit code: $LASTEXITCODE"
}

Write-Section 'Windows and virtual hardware'
Get-CimInstance Win32_OperatingSystem |
    Select-Object Caption, Version, BuildNumber, OSArchitecture |
    Format-List
Get-CimInstance Win32_ComputerSystem |
    Select-Object Manufacturer, Model, HypervisorPresent,
        @{Name='MemoryGiB';Expression={[math]::Round($_.TotalPhysicalMemory / 1GB, 2)}} |
    Format-List
Get-CimInstance Win32_Processor |
    Select-Object Name, Architecture, NumberOfCores, NumberOfLogicalProcessors,
        VirtualizationFirmwareEnabled, VMMonitorModeExtensions, SecondLevelAddressTranslationExtensions |
    Format-List
Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' |
    Select-Object DeviceID,
        @{Name='CapacityGiB';Expression={[math]::Round($_.Size / 1GB, 2)}},
        @{Name='FreeGiB';Expression={[math]::Round($_.FreeSpace / 1GB, 2)}} |
    Format-Table -AutoSize

Write-Section 'Windows optional features'
foreach ($feature in 'Microsoft-Windows-Subsystem-Linux', 'VirtualMachinePlatform', 'Microsoft-Hyper-V') {
    try {
        Get-WindowsOptionalFeature -Online -FeatureName $feature -ErrorAction Stop |
            Select-Object FeatureName, State
    } catch {
        [pscustomobject]@{ FeatureName = $feature; State = "Unavailable: $($_.Exception.Message)" }
    }
}

Write-Section 'Remote management'
Get-Service -Name TermService, sshd, WinRM, Tailscale -ErrorAction SilentlyContinue |
    Select-Object Name, Status, StartType |
    Format-Table -AutoSize
Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue |
    Where-Object LocalPort -In 22, 3389, 5985, 5986 |
    Select-Object LocalAddress, LocalPort |
    Sort-Object LocalPort, LocalAddress |
    Format-Table -AutoSize

Write-Section 'WSL inventory'
if (Get-Command wsl.exe -ErrorAction SilentlyContinue) {
    Invoke-WslInventory @('--version')
    Invoke-WslInventory @('--list', '--verbose')
    Invoke-WslInventory @('--list', '--online')
} else {
    Write-Output 'wsl.exe not found.'
}

Write-Section 'Existing development tools'
foreach ($tool in 'ssh.exe', 'git.exe', 'codex.exe', 'node.exe', 'tailscale.exe') {
    $command = Get-Command $tool -ErrorAction SilentlyContinue
    if ($command) {
        Write-Output "$tool found"
        if ($tool -in 'git.exe', 'codex.exe', 'node.exe') { & $command.Source --version }
    } else {
        Write-Output "$tool not found on PATH"
    }
}

Write-Section 'Official HTTPS endpoints without credentials'
$endpoints = [ordered]@{
    'Fedora 45 repositories' = 'https://mirrors.fedoraproject.org/metalink?repo=fedora-45&arch=x86_64'
    'OpenAI Codex releases' = 'https://github.com/openai/codex/releases'
    'ChatGPT sign-in origin' = 'https://chatgpt.com/'
    'OpenAI API' = 'https://api.openai.com/v1/models'
}
foreach ($label in $endpoints.Keys) {
    $status = & curl.exe -q -sS -L --head --connect-timeout 5 --max-time 10 --output NUL --write-out '%{http_code}' $endpoints[$label]
    Write-Output "$label | HTTP $status | curl exit $LASTEXITCODE"
}
