[CmdletBinding()]
param(
    [string] $LabDirectory = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\mall-023",
    [switch] $ReliabilityLab,
    [switch] $HardeningLab,
    [string] $DebianArchive = '',
    [string] $DebianMirrorRoot = ''
)

$ErrorActionPreference = 'Stop'
$env:WSL_UTF8 = '1'
$lab = [IO.Path]::GetFullPath($LabDirectory)
$assets = Join-Path $lab 'assets'
$store = Join-Path $lab 'wsl'
if ($HardeningLab -and $ReliabilityLab) { throw 'Choose one explicit lab generation.' }
$distro = if ($HardeningLab) { 'AgentOS-Mall-Hardening-025' } elseif ($ReliabilityLab) { 'AgentOS-Mall-Reliability-024' } else { 'AgentOS-Mall-Lab' }
if ($HardeningLab -and (Split-Path -Leaf $lab) -cne 'mall-025') { throw 'Hardening lab requires the mall-025 data directory.' }
if ($ReliabilityLab -and (Split-Path -Leaf $lab) -cne 'mall-024') { throw 'Reliability lab requires the mall-024 data directory.' }
if (($DebianArchive -or $DebianMirrorRoot) -and !$ReliabilityLab -and !$HardeningLab) { throw 'Artifact reuse is available only for the reliability experiment.' }
$registered = @(& wsl.exe --list --quiet | ForEach-Object { $_.Replace([string][char]0, '').Trim() })
if ($LASTEXITCODE -ne 0 -or $registered -contains $distro -or (Test-Path -LiteralPath (Join-Path $store 'ext4.vhdx'))) {
    throw 'Dedicated distro or VHDX already exists. Keep it and use start.ps1 for subsequent runs.'
}
New-Item -ItemType Directory -Force -Path $assets,$store | Out-Null

$blob = 'sha256:40748add9f4f6f944f334cbfc286590d6e93f60fb06f6ee7ffa1b894080ad861'
$archiveHash = '54ae9782e24f4abba5eebc5cc388f983b590abb011b69f20e0e592240bb7a698'
$gzip = Join-Path $assets 'debian-13.8-slim-amd64.tar.gz'
$archive = Join-Path $assets 'debian-13.8-slim-amd64.tar'
$url = "https://registry-1.docker.io/v2/library/debian/blobs/$blob"
if ($DebianArchive) {
    $archive = (Resolve-Path -LiteralPath $DebianArchive).Path
} else {
if (!(Test-Path -LiteralPath $gzip)) {
    $token = (Invoke-RestMethod -Uri 'https://auth.docker.io/token?service=registry.docker.io&scope=repository:library/debian:pull' -TimeoutSec 25).token
    Invoke-WebRequest -Uri $url -Headers @{Authorization="Bearer $token"} -OutFile "$gzip.part" -TimeoutSec 180
    if ((Get-FileHash -LiteralPath "$gzip.part").Hash -ine $blob.Substring(7)) { throw 'Debian layer checksum failed.' }
    Move-Item -LiteralPath "$gzip.part" -Destination $gzip
}
if ((Get-FileHash -LiteralPath $gzip).Hash -ine $blob.Substring(7)) { throw 'Cached Debian layer checksum failed.' }
if (!(Test-Path -LiteralPath $archive)) {
    $input = [IO.File]::OpenRead($gzip)
    try {
        $stream = [IO.Compression.GZipStream]::new($input,[IO.Compression.CompressionMode]::Decompress)
        try {
            $output = [IO.File]::Create("$archive.part")
            try { $stream.CopyTo($output) } finally { $output.Dispose() }
        } finally { $stream.Dispose() }
    } finally { $input.Dispose() }
    if ((Get-FileHash -LiteralPath "$archive.part").Hash -ine $archiveHash) { throw 'Expanded Debian tar checksum failed.' }
    Move-Item -LiteralPath "$archive.part" -Destination $archive
}
}
if ((Get-FileHash -LiteralPath $archive).Hash -ine $archiveHash) { throw 'Cached Debian tar checksum failed.' }

& wsl.exe --import $distro $store $archive --version 2
if ($LASTEXITCODE -ne 0) { throw 'Dedicated WSL import failed.' }
$guest = @'
set -eu
export LANG=C LC_ALL=C DEBIAN_FRONTEND=noninteractive
identity=$1
mirror=${2:-}
mkdir -p /opt/agentos-mall/evidence
printf '#!/bin/sh\nexit 101\n' > /usr/sbin/policy-rc.d
chmod 755 /usr/sbin/policy-rc.d
if test -n "$mirror"; then
    printf 'deb [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] file:%s/debian trixie main\ndeb [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] file:%s/debian-security trixie-security main\n' "$mirror" "$mirror" >/opt/agentos-mall/evidence/lab-archive.list
    set -- -o Dir::Etc::sourcelist=/opt/agentos-mall/evidence/lab-archive.list -o Dir::Etc::sourceparts=-
else set --; fi
apt-get "$@" -o Acquire::Retries=2 -o Acquire::http::Timeout=30 update
apt-get "$@" --yes --no-install-recommends --download-only install ca-certificates docker.io docker-cli docker-compose
for archive in /var/cache/apt/archives/*.deb; do
    if test -f "$archive"; then sha256sum "$archive"; fi
done > /opt/agentos-mall/evidence/debian-packages.sha256
apt-get "$@" --yes --no-install-recommends install ca-certificates docker.io docker-cli docker-compose
dpkg-query -W > /opt/agentos-mall/evidence/debian-packages.tsv
printf '%s\n' "$identity" > /opt/agentos-mall/dedicated-distro
# end
'@
$arguments = @($distro)
if ($DebianMirrorRoot) {
    $mirror = (Resolve-Path -LiteralPath $DebianMirrorRoot).Path
    $guestMirror = (& wsl.exe -d $distro --exec wslpath -u $mirror | Select-Object -Last 1).Trim()
    if ($LASTEXITCODE -or $guestMirror -notmatch '^/mnt/[a-z]/[A-Za-z0-9._/-]+$') { throw 'Unexpected mirror path in guest.' }
    $arguments += $guestMirror
}
$guest | & wsl.exe -d $distro --user root --exec /bin/sh -s -- @arguments
if ($LASTEXITCODE -ne 0) { throw 'Private guest package installation failed. Keep the existing dedicated VHDX for recovery.' }
