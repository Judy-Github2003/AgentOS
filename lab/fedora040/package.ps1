#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [Alias('OutFile','Output')]
    [string] $OutputPath = 'AgentOS-Fedora-0.4.6-src.tgz'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$dest = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
if ($dest -notmatch '\.(tgz|tar\.gz)$') { throw 'Choose a new .tgz or .tar.gz path.' }
$files = @(
    'lab/fedora040/README.md'
    'lab/fedora040/prepare.py'
    'lab/fedora040/app_profiles.py'
    'lab/fedora040/run_desktop.py'
    'lab/fedora040/desktop-mcp.sh'
    'lab/fedora040/install-local.sh'
    'lab/fedora040/install-browser.sh'
    'lab/fedora040/browser-mcp.sh'
    'lab/fedora040/browser/agentos-browser.cjs'
    'lab/fedora040/browser/package.json'
    'lab/fedora040/browser/package-lock.json'
    'lab/fedora040/browser/test-browser.cjs'
    'lab/fedora040/browser/semantic-match.cjs'
    'lab/fedora040/browser/test-semantic-match.cjs'
    'lab/fedora040/prepare-system.sh'
    'lab/fedora040/test_profiles.py'
    'lab/fedora040/check_editor.py'
    'adapters/atspi_backend.py'
    'desktop/supervisor.py'
    'mcp/agentos_server.py'
    'observer/atspi_events.py'
    'lab/openapi029/Cargo.toml'
    'lab/openapi029/Cargo.lock'
    'lab/openapi029/src/main.rs'
    'lab/openapi029/src/bin/agentos-spaces.rs'
    'lab/openapi029/tests/stdio.rs'
    'offline/studio/src/discovery_parser.rs'
    'offline/studio/src/discovery_parser_tests.rs'
)
$utf8 = [Text.UTF8Encoding]::new($false, $true)
$digests = [Text.StringBuilder]::new()
$archive = [IO.MemoryStream]::new()
function Write-SourceEntry([string] $RelativeName, [byte[]] $Bytes) {
    $item = [System.Formats.Tar.UstarTarEntry]::new(
        [System.Formats.Tar.TarEntryType]::RegularFile, $RelativeName)
    $item.Uid = 0
    $item.Gid = 0
    $item.UserName = ''
    $item.GroupName = ''
    $item.ModificationTime = [DateTimeOffset]::UnixEpoch
    $item.Mode = [IO.UnixFileMode]$(if ($RelativeName.EndsWith('.sh')) { 493 } else { 420 })
    $payload = [IO.MemoryStream]::new($Bytes, $false)
    try {
        $item.DataStream = $payload
        $tar.WriteEntry($item)
    } finally { $payload.Dispose() }
}
try {
    $gzip = [IO.Compression.GZipStream]::new($archive, [IO.Compression.CompressionLevel]::Optimal, $true)
    try {
        $tar = [System.Formats.Tar.TarWriter]::new($gzip, [System.Formats.Tar.TarEntryFormat]::Ustar, $true)
        try {
            foreach ($relative in $files) {
                $source = Get-Item -LiteralPath (Join-Path $repo $relative)
                if ($source.PSIsContainer -or $source.LinkType -or $source.Length -gt 1MB) {
                    throw "Unexpected source file type or size for $relative"
                }
                $content = [IO.File]::ReadAllText($source.FullName, $utf8).ReplaceLineEndings([string][char]10)
                $bytes = $utf8.GetBytes($content)
                $sha = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
                [void] $digests.Append("$sha  $relative").Append([char]10)
                Write-SourceEntry $relative $bytes
            }
            Write-SourceEntry 'SHA256SUMS' ($utf8.GetBytes($digests.ToString()))
        } finally { $tar.Dispose() }
    } finally { $gzip.Dispose() }
    [void] [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest))
    $file = [IO.File]::Open($dest, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try { $archive.WriteTo($file) } finally { $file.Dispose() }
} finally { $archive.Dispose() }
[pscustomobject]@{Path=$dest; SourceFiles=$files.Count; SHA256=(Get-FileHash -LiteralPath $dest).Hash.ToLowerInvariant()}
