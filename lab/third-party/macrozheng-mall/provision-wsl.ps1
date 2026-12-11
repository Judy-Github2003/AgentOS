[CmdletBinding()]
param([string] $LabDirectory = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\mall-023")

$ErrorActionPreference = 'Stop'
$env:WSL_UTF8 = '1'
$lab = [IO.Path]::GetFullPath($LabDirectory)
$assets = Join-Path $lab 'assets'
$store = Join-Path $lab 'wsl'
$distro = 'AgentOS-Mall-Lab'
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
if ((Get-FileHash -LiteralPath $archive).Hash -ine $archiveHash) { throw 'Cached Debian tar checksum failed.' }

& wsl.exe --import $distro $store $archive --version 2
if ($LASTEXITCODE -ne 0) { throw 'Dedicated WSL import failed.' }
$guest = @'
set -eu
export DEBIAN_FRONTEND=noninteractive
mkdir -p /opt/agentos-mall/evidence
printf '#!/bin/sh\nexit 101\n' > /usr/sbin/policy-rc.d
chmod 755 /usr/sbin/policy-rc.d
apt-get -o Acquire::Retries=2 -o Acquire::http::Timeout=30 update
apt-get --yes --no-install-recommends --download-only install ca-certificates docker.io docker-cli docker-compose
sha256sum /var/cache/apt/archives/*.deb > /opt/agentos-mall/evidence/debian-packages.sha256
apt-get --yes --no-install-recommends install ca-certificates docker.io docker-cli docker-compose
dpkg-query -W > /opt/agentos-mall/evidence/debian-packages.tsv
printf 'AgentOS-Mall-Lab\n' > /opt/agentos-mall/dedicated-distro
'@
& wsl.exe -d $distro --user root --exec /bin/bash -ceu $guest
if ($LASTEXITCODE -ne 0) { throw 'Private guest package installation failed. Keep the existing dedicated VHDX for recovery.' }
