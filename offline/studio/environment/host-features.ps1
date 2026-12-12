$ErrorActionPreference = 'SilentlyContinue'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8

function Query([string] $query) {
    @(Get-CimInstance -Query $query -OperationTimeoutSec 4)
}
$features = Query "SELECT Name, InstallState FROM Win32_OptionalFeature WHERE Name='VirtualMachinePlatform' OR Name='Microsoft-Hyper-V-All'"
$vmp = $features | Where-Object Name -eq 'VirtualMachinePlatform' | Select-Object -First 1
$hyperV = $features | Where-Object Name -eq 'Microsoft-Hyper-V-All' | Select-Object -First 1
$computer = Query 'SELECT HypervisorPresent FROM Win32_ComputerSystem' | Select-Object -First 1
$processor = Query 'SELECT VirtualizationFirmwareEnabled FROM Win32_Processor' | Select-Object -First 1

$inventory = $null
if ($hyperV.InstallState -eq 1 -and (Get-Command Get-VM -ErrorAction SilentlyContinue)) {
    try { $inventory = @(Get-VM -ErrorAction Stop).Count } catch {}
}
[ordered]@{
    hyperVInventory = $inventory
    firmware = $processor.VirtualizationFirmwareEnabled
    hypervisor = $computer.HypervisorPresent
    vmp = if ($vmp) { [int]$vmp.InstallState } else { $null }
    hyperV = if ($hyperV) { [int]$hyperV.InstallState } else { $null }
} | ConvertTo-Json -Compress
