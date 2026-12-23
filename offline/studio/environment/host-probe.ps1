$ErrorActionPreference = 'SilentlyContinue'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8

# These fields use the registry or Windows APIs and are kept separate from CIM.
$os = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$windows = $null
if ($os.CurrentBuildNumber -and $os.ProductName) {
    $product = $os.ProductName
    if ($os.InstallationType -eq 'Client' -and [int]$os.CurrentBuildNumber -ge 22000) {
        $product = $product -replace '^Windows 10\b', 'Windows 11'
    }
    $arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
    $build = $os.CurrentBuildNumber
    if ($null -ne $os.UBR) { $build += ".$($os.UBR)" }
    $windows = "$product $($os.DisplayVersion), Build $build, $arch".Trim()
}
$cpu = Get-ItemProperty -LiteralPath 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0'
$ram = $null
try {
    Add-Type -AssemblyName Microsoft.VisualBasic -ErrorAction Stop
    $ram = [Microsoft.VisualBasic.Devices.ComputerInfo]::new().TotalPhysicalMemory
} catch {}
$disk = $null
if ($env:SystemDrive) {
    try { $disk = [IO.DriveInfo]::new($env:SystemDrive).AvailableFreeSpace } catch {}
}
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
$vmwareVersion = ExecutableVersion $vmwarePath
$virtualboxVersion = ExecutableVersion $boxPath
if (!$vmwareVersion) { $vmwarePath = $null }
if (!$virtualboxVersion) { $boxPath = $null }
[ordered]@{
    capturedAt = (Get-Date).ToString('o')
    windows = $windows
    cpu = if ($cpu.ProcessorNameString) {"$($cpu.ProcessorNameString), $([Environment]::ProcessorCount) logical processors"} else {$null}
    ram = $ram
    disk = $disk
    diskName = $env:SystemDrive
    vmpPending = Test-Path -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending'
    admin = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    powershell = $PSVersionTable.PSVersion.ToString()
    credentials = if ((Get-Command cmdkey.exe) -and $vault) { $vault.StartType.ToString() } else { $null }
    webview2 = $webview
    hyperVCmdlets = [bool](Get-Module -Name Hyper-V -ListAvailable)
    vmware = $vmwareVersion
    vmwarePath = $vmwarePath
    virtualbox = $virtualboxVersion
    virtualboxPath = $boxPath
    cheatEngine = ExecutableVersion $cheatEngine
} | ConvertTo-Json -Compress
