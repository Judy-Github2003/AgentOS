#requires -Version 7.2
param(
    [switch] $MalformedProfile,
    [string] $Evidence,
    [string] $Work = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\integration-028\platform",
    [string] $Executable = "$env:USERPROFILE\Downloads\AgentOS-CE-MCP-Windows\AgentOS-CE-MCP.exe"
)
$ErrorActionPreference='Stop'
if ((Get-FileHash $Executable).Hash -ne 'e81a7e99ba5225bbec1b4c77bf17fee6df16a2565c8aaafd65afbc7dc519b64a') { throw 'Unexpected CE MCP executable' }
$dir = Join-Path $Work ('ce-offline-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $dir
$start = [Diagnostics.ProcessStartInfo]::new()
$start.FileName = $Executable
$start.WorkingDirectory = $dir
$start.Environment.Clear()
$start.Environment['SYSTEMROOT']=$env:SYSTEMROOT
foreach($key in 'APPDATA','LOCALAPPDATA','USERPROFILE','TEMP','TMP') { $start.Environment[$key]=$dir }
if (!$MalformedProfile) {
    $start.Environment['LOCALAPPDATA']="$dir\AppData\Local"
    $null=New-Item -ItemType Directory -Path "$dir\AppData\Local" -Force
}
$start.CreateNoWindow = $true
$start.UseShellExecute = $false
$start.RedirectStandardInput=$true
$start.RedirectStandardOutput=$true
$start.StandardOutputEncoding = [Text.Encoding]::UTF8
$p=[Diagnostics.Process]::Start($start)
try {
    function Invoke-LabRpc([int]$id,[string]$method,[hashtable]$params) {
        $rpc=@{jsonrpc='2.0';method=$method;params=$params}
        if ($id) { $rpc.id=$id }
        $p.StandardInput.WriteLine(($rpc | ConvertTo-Json -Compress -Depth 8))
        if ($id) {
            $line=$p.StandardOutput.ReadLineAsync().WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult()
            $response=$line | ConvertFrom-Json
            if ($response.id -ne $id -or $response.error -or $response.result.isError) { throw "Unexpected response $id" }
            return $response.result
        }
    }
    $init=Invoke-LabRpc 1 initialize @{protocolVersion='2025-11-25';capabilities=@{};clientInfo=@{name='agentos-local-lab';version='0.2.8'}}
    Invoke-LabRpc 0 'notifications/initialized' @{}
    $list=Invoke-LabRpc 2 'tools/list' @{}
    $status=Invoke-LabRpc 3 'tools/call' @{name='ce_status';arguments=@{}}
    $lifecycle=Invoke-LabRpc 4 'tools/call' @{name='ce_lifecycle';arguments=@{}}
    $result=[ordered]@{
        mode='isolated-empty-profile-and-builtin-sample'
        protocolVersion=$init.protocolVersion
        serverInfo=$init.serverInfo
        tools=$list.tools.name
        status=($status.content[0].text | ConvertFrom-Json)
        lifecycle=($lifecycle.content[0].text | ConvertFrom-Json)
    }
    $result | ConvertTo-Json -Depth 12 | Set-Content "$dir\ce-offline.json"
    if ($Evidence) {
        $name = if ($MalformedProfile) { 'ce-invalid-profile.json' } else { 'ce-offline.json' }
        Copy-Item -LiteralPath "$dir\ce-offline.json" -Destination "$Evidence\$name"
    }
    Get-Content "$dir\ce-offline.json"
    $expected = if ($MalformedProfile) { 'unavailable' } else { 'absent' }
    if ($list.tools.Count -ne 8 -or $result.status.bridge.state -ne $expected -or $result.lifecycle.source -ne 'synthetic:reordered-orders' -or
        $result.status.bridge.verifiedLiveSession -ne $false -or $result.status.processAccess -ne $false) { throw 'Check CE sample boundaries' }
} finally {
    $p.StandardInput.Close()
    if (!$p.WaitForExit(2000)) { $p.Kill(); $p.WaitForExit() }
    $p.Dispose()
}
