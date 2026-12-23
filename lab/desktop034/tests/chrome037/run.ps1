#Requires -Version 7.4
[CmdletBinding()]param(
  [Parameter(Mandatory)][string]$Studio,
  [string]$Output = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\desktop037\chrome",
  [string]$Isolated = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\studio-035-desktop\dist-acceptance\Isolated.exe",
  [string]$Python = "$env:USERPROFILE\Downloads\AgentOS-MCP-Console-0.3.6\live\python\python.exe",
  [string]$Chrome = "C:\Program Files\Google\Chrome\Application\chrome.exe"
)
$ErrorActionPreference = 'Stop'
$runner = (Resolve-Path -LiteralPath $Isolated).Path
$node = (Get-Command node.exe -CommandType Application | Select-Object -First 1).Source
$Studio=(Resolve-Path -LiteralPath $Studio).Path
$loader=(Resolve-Path -LiteralPath (Join-Path (Split-Path -Parent $Studio) "WebView2Loader.dll")).Path
$Chrome=(Resolve-Path -LiteralPath $Chrome).Path
$Python=(Resolve-Path -LiteralPath $Python).Path
if ((Split-Path $runner -Leaf) -ne 'Isolated.exe' -or (Split-Path $Chrome -Leaf) -ne 'chrome.exe') {throw 'Wrong test launcher or target executable'}
$run = Join-Path ([IO.Path]::GetFullPath($Output)) ('run-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $run | Out-Null
Write-Output $run
$files=@($runner,$node,$Python,$Studio,$loader,$Chrome,"$PSScriptRoot\test.py","$PSScriptRoot\runner.cjs","$PSScriptRoot\run.ps1","$PSScriptRoot\verify.py")
$files | ForEach-Object {
  [PSCustomObject]@{file=(Split-Path $_ -Leaf);version=(Get-Item -LiteralPath $_).VersionInfo.FileVersion;sha256=(Get-FileHash -LiteralPath $_).Hash}
} | ConvertTo-Json | Set-Content -Encoding utf8 -LiteralPath "$run\versions.json"
& $runner $node "$PSScriptRoot\runner.cjs" $Python $Studio $Chrome $run
$result=$LASTEXITCODE
if (Test-Path "$run\summary.json") {Get-Content -LiteralPath "$run\summary.json" -Encoding utf8}
if ($result -ne 0) {exit $result}
& $Python -I -B -X utf8 "$PSScriptRoot\verify.py" $run
exit $LASTEXITCODE
