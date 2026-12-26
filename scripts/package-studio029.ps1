#Requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$StudioDir,
    [Parameter(Mandatory)][string]$BaseDir,
    [Parameter(Mandatory)][string]$LabsDir,
    [Parameter(Mandatory)][string]$OpenApiExe,
    [Parameter(Mandatory)][string]$OutDir,
    [string]$LiveRuntime,
    [Parameter(Mandatory)][string]$BrowserModules,
    [string]$DesktopDir = [IO.Path]::Combine($StudioDir, 'desktop'),
    [string]$NotionExe = [IO.Path]::Combine($StudioDir, 'agentos-notion-mcp.exe')
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$version = (Get-Content -LiteralPath "$repo/offline/studio/tauri.conf.json" -Raw -Encoding utf8 | ConvertFrom-Json).version
if ($version -cnotmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$') { throw 'Expected a stable Studio version.' }
$utf8 = [Text.UTF8Encoding]::new($false, $true)
$cwd = (Get-Location).ProviderPath
$StudioDir = [IO.Path]::GetFullPath($StudioDir, $cwd)
$BaseDir = [IO.Path]::GetFullPath($BaseDir, $cwd)
$LabsDir = [IO.Path]::GetFullPath($LabsDir, $cwd)
$OpenApiExe = [IO.Path]::GetFullPath($OpenApiExe, $cwd)
$NotionExe = [IO.Path]::GetFullPath($NotionExe, $cwd)
$OutDir = [IO.Path]::GetFullPath($OutDir, $cwd)
if (Test-Path -LiteralPath $OutDir) { throw "Choose a new output directory. Nothing was overwritten: $OutDir" }

function Get-StudioInputFile([string]$Root, [string]$Relative) {
    # Reject traversal, alternate streams, ambiguous Windows names and linked inputs.
    $path = $Root
    foreach ($part in $Relative.Split('/')) {
        if (!$part -or $part -match '[\\:*?"<>|\x00-\x1f]|[. ]$|^(CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9])(\.|$)') {
            throw "Unsafe input path: $Relative"
        }
        $path = [IO.Path]::Combine($path, $part)
        if ([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint) {
            throw "Linked input rejected: $Relative"
        }
    }
    if (![IO.File]::Exists($path)) { throw "Missing input file: $path" }
    return $path
}

$inputs = [Collections.Generic.Dictionary[string,object]]::new([StringComparer]::OrdinalIgnoreCase)
function Add-StudioInput([string]$Name, [string]$Source, [string]$Digest = '') {
    if ($inputs.ContainsKey($Name)) { throw "Duplicate package path: $Name" }
    $inputs.Add($Name, @{ Path = $Source; Hash = $Digest })
}

$baseFiles = @('agentos.exe', 'agentosd.exe', 'agentos-acp-generator.exe', 'agentos-pilotd.exe', 'router.php', '启动看板实验.cmd')
$baseTrees = @('kanboard/', 'licenses/', 'mall/')
$loader = 'WebView2Loader.dll'
if ([IO.File]::Exists([IO.Path]::Combine($StudioDir, $loader))) {
    Add-StudioInput $loader (Get-StudioInputFile $StudioDir $loader)
} else {
    $baseFiles += $loader
}
foreach ($source in @('base', 'labs')) {
    $root = if ($source -eq 'base') { $BaseDir } else { $LabsDir }
    $manifestPath = Get-StudioInputFile $root 'SHA256SUMS.txt'
    $manifestBytes = [IO.File]::ReadAllBytes($manifestPath)
    $manifestText = $utf8.GetString($manifestBytes).TrimStart([char]0xfeff)
    $count = 0
    foreach ($line in ($manifestText -split '\r?\n')) {
        if (!$line) { continue }
        if ($line -cnotmatch '^([a-fA-F0-9]{64})  (\S.*)$') { throw "Malformed SHA-256 manifest in $root" }
        $digest, $relative = $Matches[1].ToLowerInvariant(), $Matches[2]
        if ($source -eq 'base') {
            # Keep the signed Mall ACP intact, including its own embedded evidence.
            if ($relative -cnotin $baseFiles -and $relative -cnotmatch '^(kanboard|licenses|mall)/') { continue }
            $name = $relative
        } else {
            $name = "labs/$relative"
        }
        Add-StudioInput $name (Get-StudioInputFile $root $relative) $digest
        $count++
    }
    if (!$count) { throw "No inputs listed for $source" }
    if ($source -eq 'labs') {
        # Preserve the original manifest bytes, including their line endings.
        $inputs.Add('labs/SHA256SUMS.txt', @{ Bytes = $manifestBytes; Hash = '' })
    }
}
foreach ($file in $baseFiles) {
    if (!$inputs.ContainsKey($file)) { throw "Base manifest lacks $file" }
}
foreach ($tree in $baseTrees) {
    if (!($inputs.Keys -clike "$tree*")) { throw "Base manifest lacks $tree" }
}
if ([version]$version -ge [version]'0.3.6') {
    if (!$LiveRuntime) { throw 'Provide the directory created by lab/live036/runtime/rebuild.ps1 using -LiveRuntime' }
    $runtime=(Resolve-Path -LiteralPath $LiveRuntime).Path
    $engine=Join-Path $repo 'lab/live036'
    foreach ($it in 'live_host.py','THIRD_PARTY.md') {
        Add-StudioInput "live/$it" (Get-StudioInputFile $engine $it)
    }
    foreach ($sub in 'python','licenses','freefall_win') {
        $origin=if ($sub -eq 'freefall_win') { $engine } else { $runtime }
        foreach ($file in Get-ChildItem -LiteralPath (Join-Path $origin $sub) -Recurse -File -Force) {
            $n=[IO.Path]::GetRelativePath($origin,$file.FullName).Replace('\','/')
            if ($n.Contains('__pycache__/') -or $n.EndsWith('.pyc')) { continue }
            if($sub -eq 'freefall_win' -and (!$n.EndsWith('.py') -or $file.Name -in @('mcp_server.py','__main__.py','cli.py','updater.py'))){continue}
            Add-StudioInput "live/$n" (Get-StudioInputFile $origin $n)
        }
    }
}
Add-StudioInput 'desktop/agent-desktop.exe' (Get-StudioInputFile $DesktopDir 'agent-desktop.exe') '48a53a92809ea506985ae67d3961327474670964899307e0657ca65ae811192c'
Add-StudioInput 'desktop/LICENSE' (Get-StudioInputFile $DesktopDir 'LICENSE') 'cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30'
$observer = Join-Path $repo 'lab/observed050'
Add-StudioInput 'labs/observed/explore.mjs' (Get-StudioInputFile (Join-Path $repo 'lab/discovery054') 'explore.mjs')
Add-StudioInput 'labs/observed/graph.cjs' (Get-StudioInputFile (Join-Path $repo 'lab/discovery054') 'graph.cjs')
Add-StudioInput 'labs/observed/observed.cjs' (Get-StudioInputFile $observer 'observed.cjs')
$browserLib = [IO.Path]::GetFullPath($BrowserModules, $cwd)
$pw = Get-StudioInputFile $browserLib 'playwright-core/package.json'
$expectedPlaywright = (Get-Content -Raw "$repo/lab/fedora040/browser/package.json" | ConvertFrom-Json).dependencies.'playwright-core'
if ((Get-Content -LiteralPath $pw -Raw | ConvertFrom-Json).version -cne $expectedPlaywright) { throw 'Incorrect Playwright runtime version' }
foreach ($component in Get-ChildItem -LiteralPath (Join-Path $browserLib 'playwright-core') -File -Force -Recurse) {
    $n=[IO.Path]::GetRelativePath($browserLib,$component.FullName).Replace('\','/')
    Add-StudioInput "labs/observed/node_modules/$n" (Get-StudioInputFile $browserLib $n)
}
Add-StudioInput 'AgentOS-Studio.exe' (Get-StudioInputFile $StudioDir 'AgentOS-Studio.exe')
Add-StudioInput 'AgentOS-Business.exe' (Get-StudioInputFile $StudioDir 'agentos-business.exe')
Add-StudioInput 'labs/openapi/agentos-openapi-mcp.exe' (Get-StudioInputFile ([IO.Path]::GetDirectoryName($OpenApiExe)) ([IO.Path]::GetFileName($OpenApiExe)))
Add-StudioInput 'labs/notion/agentos-notion-mcp.exe' (Get-StudioInputFile ([IO.Path]::GetDirectoryName($NotionExe)) ([IO.Path]::GetFileName($NotionExe)))
Add-StudioInput '开始使用.md' (Get-StudioInputFile $repo 'docs/studio-031.md')
Add-StudioInput 'Connect-Notion.ps1' (Get-StudioInputFile $repo 'scripts/Connect-Notion.ps1')
$inputs.Add('VERSION', @{ Bytes = $utf8.GetBytes($version); Hash = '' })

function Write-StudioEntry([IO.Compression.ZipArchive]$Archive, [string]$Name, [hashtable]$Item) {
    if ($Item.ContainsKey('Bytes')) {
        $stream = [IO.MemoryStream]::new($Item.Bytes, $false)
    } else {
        $stream = [IO.File]::OpenRead($Item.Path)
    }
    try {
        # Use the same handle for verification and compression. No temporary copies of the inputs.
        $hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)).ToLowerInvariant()
        if ($Item.Hash -and $hash -cne $Item.Hash) { throw "SHA-256 mismatch: $Name" }
        $stream.Position = 0
        $entry = $Archive.CreateEntry($Name, [IO.Compression.CompressionLevel]::Optimal)
        $entry.LastWriteTime = [DateTimeOffset]::new(2000, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
        $target = $entry.Open()
        try { $stream.CopyTo($target) } finally { $target.Dispose() }
        return "$hash  $Name"
    } finally { $stream.Dispose() }
}

$zipName = "AgentOS-MCP-Console-$version.zip"
$zipPath = [IO.Path]::Combine($OutDir, $zipName)
[void](New-Item -ItemType Directory -Path $OutDir)
$stream = [IO.File]::Open($zipPath, [IO.FileMode]::CreateNew, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
$complete = $false
try {
    $archive = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create, $true, $utf8)
    try {
        [string[]]$names = $inputs.Keys
        [Array]::Sort($names, [StringComparer]::Ordinal)
        $rows = foreach ($name in $names) { Write-StudioEntry $archive $name $inputs[$name] }
        $manifest = $utf8.GetBytes(($rows -join [char]10) + [char]10)
        [void](Write-StudioEntry $archive 'SHA256SUMS.txt' @{ Bytes = $manifest; Hash = '' })
    } finally { $archive.Dispose() }
    $stream.Position = 0
    $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)).ToLowerInvariant()
    $sidecar = [IO.File]::Open("$zipPath.sha256", [IO.FileMode]::CreateNew)
    try {
        $bytes = $utf8.GetBytes("$digest  $zipName" + [char]10)
        $sidecar.Write($bytes, 0, $bytes.Length)
    } finally { $sidecar.Dispose() }
    $complete = $true
} finally {
    $stream.Dispose()
    if (!$complete) { Remove-Item -LiteralPath $zipPath -Force }
}
Write-Host "Packaged $($inputs.Count) files plus SHA256SUMS.txt in $zipPath"
Write-Host "$digest  $zipName"
