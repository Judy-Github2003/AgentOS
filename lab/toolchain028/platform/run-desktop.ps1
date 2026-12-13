#requires -Version 7.2
param(
 [string] $Jdk = "$env:USERPROFILE\.jdks\openjdk-24.0.2",
 [string] $Work = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\integration-028\platform",
 [string] $Operation = ([guid]::NewGuid().ToString("N"))
)
$ErrorActionPreference='Stop'
if ($Operation -cnotmatch '^[0-9a-f]{32}$') { throw 'Bad synthetic operation id' }
$working = Join-Path $Work "desktop-$Operation"
$null = New-Item -ItemType Directory -Path $working
$oldTemp = $env:TEMP
$oldTmp = $env:TMP
$env:TEMP = $env:TMP = $working
Push-Location $working
try {
    $csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"
    $bin = Join-Path $Jdk bin
    $probe = Join-Path $working Probe.exe
    & "$csc\csc.exe" /nologo /platform:x64 "/out:$probe" "/r:$csc\WPF\UIAutomationClient.dll" "/r:$csc\WPF\UIAutomationTypes.dll" "/r:$csc\WPF\WindowsBase.dll" "$PSScriptRoot\DesktopProbe.cs"
    if ($LASTEXITCODE) { throw 'C# build failed' }
    & "$bin\javac.exe" "-J-Djava.io.tmpdir=$working" -d "$working" "$PSScriptRoot\Synthetic.java"
    if ($LASTEXITCODE) { throw 'JDK build failed' }
    $javaArgs = @("-Djava.io.tmpdir=$working", "-Duser.home=$working", '-cp', '.', 'Synthetic', $Operation)
    $commits = & "$bin\java.exe" @javaArgs record
    if ($LASTEXITCODE -or $commits -ne 1) { throw 'JFR producer failed' }
    & "$bin\jfr.exe" print --events agentos.synthetic.Decision --json synthetic.jfr > decisions.json
    if ($LASTEXITCODE) { throw 'JFR reader failed' }
    $events = (Get-Content -Raw decisions.json | ConvertFrom-Json).recording.events
    if ($events.Count -ne 2 -or $events.values.operation -join ',' -ne "$Operation,$Operation" -or
        $events.values.result -join ',' -ne 'accepted,duplicate' -or $events.values.request -join ',' -ne 'request-0,request-1') { throw 'JFR pairing failed' }
    $receipt = [ordered]@{operation=$Operation; jfr=@{version=(& "$bin\jfr.exe" version); events=$events.Count; commits=[int]$commits}; errors=@()}
    $com = & $probe com $Operation
    if ($LASTEXITCODE) { $receipt.errors += 'COM' } else { $receipt.com = $com | ConvertFrom-Json }
    foreach ($mode in 'uia','java') {
        $start = [Diagnostics.ProcessStartInfo]::new()
        $start.WorkingDirectory = $working
        $start.CreateNoWindow = $true
        $start.UseShellExecute = $false
        if ($mode -eq 'uia') {
            $start.FileName = $probe
            $start.ArgumentList.Add('form')
            $start.ArgumentList.Add($Operation)
        } else {
            $start.FileName = "$bin\java.exe"
            $start.ArgumentList.Add('-Djavax.accessibility.assistive_technologies=com.sun.java.accessibility.AccessBridge')
            foreach($arg in ($javaArgs + 'bridge')) { $start.ArgumentList.Add($arg) }
        }
        $process = [Diagnostics.Process]::Start($start)
        try {
            $row = & $probe $mode $Operation $process.Id "$bin\windowsaccessbridge-64.dll"
            if ($LASTEXITCODE) { $receipt.errors += $mode } else { $receipt[$mode] = $row | ConvertFrom-Json }
        } finally {
            if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
            $process.Dispose()
        }
    }
    $receipt | ConvertTo-Json -Depth 8 | Set-Content desktop.json
    Get-Content desktop.json
    if ($receipt.errors.Count) { throw 'One or more desktop probes failed' }
} finally {
    Pop-Location
    $env:TEMP = $oldTemp
    $env:TMP = $oldTmp
}
