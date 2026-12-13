#requires -Version 7.2
param(
 [string] $Work = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\integration-028\platform",
 [string] $Operation = ([guid]::NewGuid().ToString("N"))
)
$ErrorActionPreference = 'Stop'
if ($Operation -cnotmatch '^[a-f0-9]{32}$') { throw 'Bad operation ID' }
$working = Join-Path $Work "eventpipe-$Operation"
$null = New-Item -ItemType Directory -Path $working
$package = Join-Path $Work dotnet-trace.nupkg
if ((Get-FileHash $package).Hash -ne 'EF17F25724A55F9685BFAF8506A778EA87C2B62783ECA2CA73263226128B0D4E') { throw 'Expected pinned NuGet package' }
$libs = @('Microsoft.Diagnostics.FastSerialization', 'Microsoft.Diagnostics.Tracing.TraceEvent')
foreach ($lib in $libs) {
    tar.exe xf $package -C $working --strip-components 3 "tools/net8.0/any/$lib.dll"
    if ($LASTEXITCODE) { throw 'Reader extraction failed' }
    $assembly=[Reflection.Assembly]::LoadFrom("$working\$lib.dll")
}

$tracePath = "$working\synthetic.nettrace"
$start = [Diagnostics.ProcessStartInfo]::new()
$start.FileName = "$PSHOME\pwsh.exe"
$start.WorkingDirectory = $working
$start.CreateNoWindow = $true
$start.UseShellExecute = $false
foreach ($arg in @('-NoLogo','-NoProfile','-NonInteractive','-File',"$PSScriptRoot\emit.ps1",$Operation)) { $start.ArgumentList.Add($arg) }
$start.Environment['DOTNET_EnableEventPipe']='1'
$start.Environment['DOTNET_EventPipeOutputPath']=$tracePath
$start.Environment['DOTNET_EventPipeConfig']='AgentOS-Synthetic:0xFFFFFFFFFFFFFFFF:4'
$start.Environment['DOTNET_EventPipeCircularMB']='4'
$start.Environment['DOTNET_EnableEventPipeRundown']='0'
$start.Environment['TMP']=$start.Environment['TEMP']=$working
$start.Environment['POWERSHELL_TELEMETRY_OPTOUT']='1'
$process=[Diagnostics.Process]::Start($start)
try {
    if (!$process.WaitForExit(20000)) { $process.Kill(); throw 'Synthetic child timeout' }
    if ($process.ExitCode) { throw 'Synthetic process failed' }
} finally { $process.Dispose() }
$source=[Microsoft.Diagnostics.Tracing.EventPipeEventSource]::new($tracePath)
$rows=[Collections.Generic.List[object]]::new()
try {
    $source.Dynamic.add_All({
        param($eventData)
        if ($eventData.ProviderName -eq 'AgentOS-Synthetic' -and $eventData.EventName -eq 'Decision') {
            $rows.Add([ordered]@{
                provider=$eventData.ProviderName
                event=$eventData.EventName
                operation=$eventData.PayloadByName('operation')
                request=$eventData.PayloadByName('request')
                result=$eventData.PayloadByName('result')
            })
        }
    })
    $null = [Microsoft.Diagnostics.Tracing.EventPipeEventSource].GetMethod("Process",[type[]]@()).Invoke($source,@())
} finally { $source.Dispose() }
if ($rows.Count -ne 2 -or $rows.operation -join ',' -ne "$Operation,$Operation" -or
    $rows.request -join ',' -ne 'request-0,request-1' -or $rows.result -join ',' -ne 'accepted,duplicate') { throw 'Missing or mismatched EventPipe record' }
[ordered]@{
    framework=[Runtime.InteropServices.RuntimeInformation]::FrameworkDescription
    reader=$assembly.GetName().FullName
    bytes=(Get-Item $tracePath).Length
    sha256=(Get-FileHash $tracePath).Hash
    events=$rows
} | ConvertTo-Json -Depth 5 | Set-Content "$working\eventpipe.json"
Get-Content "$working\eventpipe.json"
