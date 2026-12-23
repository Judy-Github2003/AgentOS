[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $Adapter,
    [Parameter(Mandatory)][string] $FrozenDiscovery,
    [Parameter(Mandatory)][string] $OutputDirectory,
    [ValidateSet('0.2.3','0.2.4','0.2.5')][string] $Version = '0.2.3'
)

$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath $Adapter).FullName
$report = (Get-Item -LiteralPath $FrozenDiscovery).FullName
$out = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $out) {
    throw 'Use a fresh Mall ACP output directory.'
}
if ([IO.Path]::GetExtension($report) -cne '.md') {
    throw 'The frozen discovery evidence must be a Markdown file.'
}

$encodedTools = & $exe --schema
if ($LASTEXITCODE -ne 0) {
    throw 'The Mall adapter could not export its tool schemas.'
}
$schema = ($encodedTools -join [Environment]::NewLine) | ConvertFrom-Json -Depth 20
$tools = @($schema | ForEach-Object {
    if ($_.name -notmatch '^mall\.[a-z0-9_]+\.[a-z0-9_.]+$' -or
        $_.mutating -isnot [bool] -or $_.inputSchema.type -cne 'object') {
        throw 'Adapter emitted a tool outside the Mall ACP contract.'
    }
    [ordered]@{ name=$_.name; mutating=$_.mutating }
})
if ($tools.Count -eq 0 -or @($tools.name | Select-Object -Unique).Count -ne $tools.Count) {
    throw 'Adapter tool inventory is empty or contains duplicates.'
}

New-Item -ItemType Directory -Path $out | Out-Null
$evidenceFile = Join-Path $out 'discovery-report.md'
Copy-Item -LiteralPath $report -Destination $evidenceFile
$manifest = [ordered]@{
    id = 'macrozheng.mall'
    version = $Version
    targetCommits = [ordered]@{
        backend = 'dcaa93b3150352e5044708d7211b5bed0af4509f'
        admin = '81fc17e5a19f452bd854b106a9d59fa1ed5c7eac'
        storefront = 'b1eb3cde1d74fbf62e72195bafd9322c8149f4c8'
    }
    adapterSha256 = (Get-FileHash -LiteralPath $exe).Hash.ToLowerInvariant()
    evidenceFile = 'discovery-report.md'
    evidenceSha256 = (Get-FileHash -LiteralPath $evidenceFile).Hash.ToLowerInvariant()
    tools = $tools
}
$manifestPath = Join-Path $out 'manifest.json'
$manifest | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $manifestPath -Encoding utf8NoBOM
$schema | ConvertTo-Json -Depth 20 | Set-Content -LiteralPath (Join-Path $out 'tools.json') -Encoding utf8NoBOM
Get-Item -LiteralPath $manifestPath
