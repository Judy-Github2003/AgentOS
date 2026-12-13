#requires -Version 7.2
param(
    [string] $Jdk = "$env:USERPROFILE\.jdks\openjdk-24.0.2",
    [string] $Work = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\integration-028\platform",
    [switch] $Fetch
)
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot\prepare.ps1" -Work $Work -Fetch:$Fetch
$operation = [guid]::NewGuid().ToString("N")
# Keep this ID separate. The .NET fixture makes its own decisions.
$independent = [guid]::NewGuid().ToString("N")
& "$PSScriptRoot\run-desktop.ps1" -Operation $operation -Work $Work -Jdk $Jdk
& "$PSScriptRoot\run-eventpipe.ps1" -Operation $independent -Work $Work
& "$PSScriptRoot\run-traces.ps1" -Operation $operation -Work $Work
$evidence = Join-Path $Work "proof-$operation"
$null = New-Item -ItemType Directory -Path $evidence
$traces = (Get-ChildItem -LiteralPath $Work -Filter "traces-$operation-*" -Directory).FullName
foreach ($file in 'decisions.json','desktop.json') { Copy-Item -LiteralPath "$Work\desktop-$operation\$file" -Destination $evidence }
Copy-Item -LiteralPath "$Work\eventpipe-$independent\eventpipe.json" -Destination $evidence
foreach ($file in 'traces.json','otlp.json','spans.jsonl','response.json','jaeger.json','first.listeners.json','second.listeners.json','jaeger.listeners.json','jaeger.yaml','otelcol.yaml') {
    Copy-Item -LiteralPath "$traces\$file" -Destination $evidence
}
$paths = @(
    "$env:ProgramFiles\Cheat Engine\cheatengine-x86_64.exe",
    "$env:ProgramFiles\Reqable\Reqable.exe",
    "$env:ProgramFiles\Reqable\mcp-server.exe",
    "$env:WINDIR\System32\UIAutomationCore.dll",
    "$env:WINDIR\System32\oleaut32.dll",
    "$Jdk\bin\jfr.exe",
    "$Jdk\bin\javaaccessbridge.dll",
    "$Jdk\bin\windowsaccessbridge-64.dll",
    "$PSHOME\coreclr.dll",
    "$Work\eventpipe-$independent\Microsoft.Diagnostics.Tracing.TraceEvent.dll",
    "$Work\otelcol.exe",
    "$Work\jaeger.exe",
    "$Work\duckdb.exe",
    "$Work\desktop-$operation\synthetic.jfr"
)
$files = foreach($path in $paths) {
    if (Test-Path -LiteralPath $path) {
        $info = Get-Item -LiteralPath $path
        [ordered]@{
            name=$info.Name
            file=$info.VersionInfo.FileVersion
            product=$info.VersionInfo.ProductVersion
            sha256=(Get-FileHash -LiteralPath $path).Hash
        }
    }
}
$files | ConvertTo-Json | Set-Content "$evidence\files.json"
& "$PSScriptRoot\run-ce-offline.ps1" -Work $Work -Evidence $evidence | Out-Null
& "$PSScriptRoot\run-ce-offline.ps1" -Work $Work -Evidence $evidence -MalformedProfile | Out-Null
Push-Location $evidence
try {
    $sql = Get-Content -LiteralPath "$PSScriptRoot\reconcile.sql" -Raw
    & "$Work\duckdb.exe" -no-agent -no-init -batch -json ':memory:' -c $sql > duckdb.json
    if ($LASTEXITCODE) { throw 'DuckDB reconciliation failed' }
} finally { Pop-Location }
$checksums = Get-ChildItem -LiteralPath $evidence -File | Sort-Object Name | ForEach-Object {
    [ordered]@{file=$_.Name;sha256=(Get-FileHash -LiteralPath $_.FullName).Hash}
}
$checksums | ConvertTo-Json | Set-Content "$evidence\manifest.json"
Write-Output "Evidence directory $evidence"
& "$PSScriptRoot\verify.ps1" -Evidence $evidence
