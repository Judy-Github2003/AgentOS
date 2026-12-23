#requires -Version 7.2
param(
    [string] $Work = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\integration-028\platform",
    [switch] $Fetch
)
$ErrorActionPreference = 'Stop'
$null = New-Item -ItemType Directory -Force -Path $Work
function Confirm-LabPackage([string]$Name, [string]$Url, [string]$Digest) {
    $target = Join-Path $Work $Name
    if (!(Test-Path -LiteralPath $target) -and $Fetch) {
        $temp = "$target.$([guid]::NewGuid().ToString('N')).part"
        curl.exe --proto '=https' --proto-redir '=https' --fail --silent --show-error --location --connect-timeout 15 --max-time 300 --output $temp $Url
        if ($LASTEXITCODE -or (Get-FileHash -LiteralPath $temp).Hash -ne $Digest) { throw "$Name download or hash mismatch" }
        Move-Item -LiteralPath $temp -Destination $target
    }
    if (!(Test-Path -LiteralPath $target)) { throw "Missing $Name. Run prepare.ps1 -Fetch to obtain the pinned archives." }
    if ((Get-FileHash -LiteralPath $target).Hash -ne $Digest) { throw "$Name hash mismatch" }
}
Confirm-LabPackage otelcol.tar.gz 'https://github.com/open-telemetry/opentelemetry-collector-releases/releases/download/v0.167.0/otelcol_0.167.0_windows_amd64.tar.gz' 'c6fc1269c202c9a9135912fba44e97433adc634a627eeeb9717e4b6043588b40'
Confirm-LabPackage jaeger.tar.gz 'https://github.com/jaegertracing/jaeger/releases/download/v1.76.0/jaeger-2.13.0-windows-amd64.tar.gz' 'ec839197b5d3bf3e4ba9d177421c603c73197fe4304ec0fc644375dac2d69964'
Confirm-LabPackage dotnet-trace.nupkg 'https://api.nuget.org/v3-flatcontainer/dotnet-trace/10.0.750501/dotnet-trace.10.0.750501.nupkg' 'EF17F25724A55F9685BFAF8506A778EA87C2B62783ECA2CA73263226128B0D4E'
Confirm-LabPackage duckdb.zip 'https://github.com/duckdb/duckdb/releases/download/v2.0.1/duckdb-cli-windows-amd64.zip' '9df372514a06e9edbdca294cc43fdfbfc4e80799c8292d0964239cfcbb8718cf'
if (!(Test-Path "$Work\duckdb.exe")) {
    tar.exe xf "$Work\duckdb.zip" -C $Work duckdb.exe
    if ($LASTEXITCODE) { throw 'DuckDB extraction failed' }
}
if ((Get-FileHash "$Work\duckdb.exe").Hash -ne 'B2B1E558A07C2A5978D01B52B1738B1573019B79B701E497A1A11631324CD924') { throw 'DuckDB executable mismatch' }
if (!(Test-Path "$Work\otelcol.exe")) {
    tar.exe xf "$Work\otelcol.tar.gz" -C $Work otelcol.exe
    if ($LASTEXITCODE) { throw 'Collector extraction failed' }
}
if (!(Test-Path "$Work\jaeger.exe")) {
    tar.exe xf "$Work\jaeger.tar.gz" -C $Work --strip-components 1 jaeger-2.13.0-windows-amd64/jaeger.exe
    if ($LASTEXITCODE) { throw 'Jaeger extraction failed' }
}
if ((Get-FileHash "$Work\otelcol.exe").Hash -ne 'BAA96B250F835DCCCA8A156298EFC1D74F715BA385ECAFFEB02491DEF196F552') { throw 'Collector executable mismatch' }
if ((Get-FileHash "$Work\jaeger.exe").Hash -ne '588BDDAEE202BD378242379B614DE6608D2D4F3C370D476A83E5011687CC3EF2') { throw 'Jaeger executable mismatch' }
