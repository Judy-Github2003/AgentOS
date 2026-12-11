$ErrorActionPreference = 'SilentlyContinue'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8

function Feature([string] $name) {
    $item = Get-CimInstance Win32_OptionalFeature -Filter "Name='$name'"
    if ($item) { return ([int]$item.InstallState) }
    return $null
}
$os = Get-CimInstance Win32_OperatingSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$machine = Get-CimInstance Win32_ComputerSystem
$disk = Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$env:SystemDrive'"
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
$vault = Get-Service -Name VaultSvc
$client = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$registry = @('HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients',
              'HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients',
              'HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients')
$webview = @($registry | ForEach-Object {
    (Get-ItemProperty -LiteralPath (Join-Path $_ $client) -Name pv).pv
} | Where-Object { $_ -and $_ -ne '0.0.0.0' } | Sort-Object { [version]$_ } -Descending) |
    Select-Object -First 1
$vmCmdlets = [bool](Get-Command Get-VM -ErrorAction SilentlyContinue)
$hyperVs = $null
if ($vmCmdlets) {
    try {
        $vmCount = @(Get-VM -ErrorAction Stop).Count
        $hyperVs = "management API, $vmCount registered VM(s)"
    } catch {
        $hyperVs = 'permission_or_api'
    }
}
$vmwarePath = (Get-Command vmrun.exe).Source
if (!$vmwarePath) {
    $vmware = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\WOW6432Node\VMware, Inc.\VMware Workstation'
    if ($vmware.InstallPath) { $vmwarePath = Join-Path $vmware.InstallPath 'vmrun.exe' }
}
$boxPath = (Get-Command VBoxManage.exe).Source
if (!$boxPath) {
    $box = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Oracle\VirtualBox'
    if ($box.InstallDir) { $boxPath = Join-Path $box.InstallDir 'VBoxManage.exe' }
}
$cheatEngine = (Get-Command cheatengine-x86_64.exe).Source
if (!$cheatEngine) {
    $installRoots = @($env:ProgramFiles, [Environment]::GetFolderPath('ProgramFilesX86')) | Where-Object { $_ }
    $cheatEngine = Get-ChildItem -LiteralPath $installRoots -Directory -Filter 'Cheat Engine*' |
        ForEach-Object { Join-Path $_.FullName 'cheatengine-x86_64.exe' } |
        Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
}
function ExecutableVersion([string] $path) {
    if (!$path -or !(Test-Path -LiteralPath $path -PathType Leaf)) { return $null }
    $version = (Get-Item -LiteralPath $path).VersionInfo.FileVersion
    if ($version) { return $version }
    return 'detected'
}
[ordered]@{
    capturedAt = (Get-Date).ToString('o')
    windows = if($os) {"$($os.Caption), $($os.Version) Build $($os.BuildNumber), $($os.OSArchitecture)"} else {$null}
    cpu = if($cpu) {"$($cpu.Name); $($cpu.NumberOfLogicalProcessors) logical processors"} else {$null}
    ram = $machine.TotalPhysicalMemory
    disk = $disk.FreeSpace
    diskName = $env:SystemDrive
    firmware = $cpu.VirtualizationFirmwareEnabled
    hypervisor = $machine.HypervisorPresent
    vmp = Feature 'VirtualMachinePlatform'
    vmpPending = Test-Path -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending'
    admin = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    powershell = $PSVersionTable.PSVersion.ToString()
    credentials = if((Get-Command cmdkey.exe) -and $vault) { $vault.StartType.ToString() } else { $null }
    webview2 = $webview
    hyperV = Feature 'Microsoft-Hyper-V-All'
    hyperVCmdlets = $vmCmdlets
    hyperVMgmt = $hyperVs
    vmware = ExecutableVersion $vmwarePath
    virtualbox = ExecutableVersion $boxPath
    cheatEngine = ExecutableVersion $cheatEngine
} | ConvertTo-Json -Compress
