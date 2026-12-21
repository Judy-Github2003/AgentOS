#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$')][string]$Version,
    [Parameter(Mandatory)][string]$PackageDir,
    [Parameter(Mandatory)][string]$ExtractTo
)
$ErrorActionPreference = 'Stop'
$name = "AgentOS-MCP-Console-$Version.zip"
$zip = Join-Path $PackageDir $name
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
if ((Get-Content -LiteralPath "$zip.sha256" -Raw).TrimEnd() -cne "$hash  $name") {
    throw 'Package name or digest does not match the SHA-256 sidecar.'
}
if (Test-Path -LiteralPath $ExtractTo) { throw 'Choose a fresh extraction directory.' }
Expand-Archive -LiteralPath $zip -DestinationPath $ExtractTo
$studio = @(Get-ChildItem -LiteralPath $ExtractTo -File -Recurse -Filter AgentOS-Studio.exe)
if ($studio.Count -ne 1) { throw 'Expected exactly one packaged Studio executable.' }
$process = Start-Process -FilePath $studio[0].FullName -ArgumentList '--verify-bundle' -WorkingDirectory $studio[0].DirectoryName -WindowStyle Hidden -PassThru
try {
    if (!$process.WaitForExit(120000)) {
        $process.Kill($true)
        throw 'Packaged Studio verification timed out.'
    }
    if ($process.ExitCode -ne 0) { throw "Packaged Studio verification failed with exit code $($process.ExitCode)." }
} finally {
    $process.Dispose()
}
if ([version]$Version -ge [version]'0.3.1') {
    & node (Join-Path $PSScriptRoot 'Test-Headless.mjs') $studio[0].DirectoryName $Version | Out-Host
    if ($LASTEXITCODE) { throw 'Headless Studio verification failed.' }
}
Write-Host "Checked $name, SHA-256 $hash"
$hash
