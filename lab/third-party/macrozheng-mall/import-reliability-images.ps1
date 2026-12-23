[CmdletBinding()]
param(
    [string] $LabDirectory = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\mall-024",
    [switch] $HardeningLab,
    [string] $RegistryDirectory = ''
)

$ErrorActionPreference = 'Stop'
$env:WSL_UTF8 = '1'
$lab = [IO.Path]::GetFullPath($LabDirectory)
$leaf = if ($HardeningLab) { 'mall-025' } else { 'mall-024' }
if ((Split-Path -Leaf $lab) -cne $leaf) { throw 'Invalid reliability data directory.' }
$registry = if ($RegistryDirectory -and $HardeningLab) { (Resolve-Path -LiteralPath $RegistryDirectory).Path } else { Join-Path $lab 'registry' }
$run = Join-Path $lab 'run'
$distro = if ($HardeningLab) { 'AgentOS-Mall-Hardening-025' } else { 'AgentOS-Mall-Reliability-024' }
$mode = if ($HardeningLab) { '--hardening-025' } else { '--reliability-024' }
$script = Join-Path $PSScriptRoot 'guest-docker.sh'
$guestPath = (& wsl.exe --distribution $distro --exec wslpath -u $script | Select-Object -Last 1).Trim()
if ($LASTEXITCODE -or !$guestPath.StartsWith('/mnt/')) { throw 'Invalid reliability Docker script path.' }
$docker = @('--distribution', $distro, '--user', 'root', '--exec', '/bin/bash', $guestPath, $mode)
& wsl.exe @docker start
if ($LASTEXITCODE) { throw 'Private Docker Engine not verified.' }

$services = @{
    'eclipse-temurin' = @('mall-admin', 'mall-portal')
    'nginx' = @('web')
    'mysql' = @('mysql')
    'mongo' = @('mongo')
    'redis' = @('redis')
    'rabbitmq' = @('rabbitmq')
}
$refs = Select-String -LiteralPath (Join-Path $PSScriptRoot 'compose.yaml') -Pattern '^\s*image:\s*(\S+)'
$pins = @{}
foreach ($match in $refs) {
    $ref = $match.Matches[0].Groups[1].Value
    $pins[($ref.Split('/')[-1]).Split(':')[0]] = $ref
}
$resolved = [ordered]@{}
$evidence = foreach ($name in ($services.Keys | Sort-Object)) {
    $archive = Join-Path $registry "$name.tar"
    $record = Get-Content -LiteralPath (Join-Path $registry "$name.json") -Raw | ConvertFrom-Json
    if ($record.source -cne $pins[$name] -or $record.config -cnotmatch '^sha256:[a-f0-9]{64}$' -or
        (Get-FileHash -LiteralPath $archive).Hash -ine $record.sha256) { throw "Unverified image archive $name." }
    $mount = (& wsl.exe --distribution $distro --exec wslpath -u $archive | Select-Object -Last 1).Trim()
    if ($LASTEXITCODE -or !$mount.StartsWith('/mnt/')) { throw "Invalid image archive path for $name." }
    & wsl.exe @docker load -i $mount | Out-Host
    if ($LASTEXITCODE) { throw "Docker rejected image $name." }
    $id = (& wsl.exe @docker image inspect $record.config --format '{{.Id}}' | Select-Object -Last 1).Trim()
    if ($LASTEXITCODE -or $id -cne $record.config) { throw "Unexpected Docker image ID $name." }
    foreach ($service in $services[$name]) { $resolved[$service] = @{ image = $id } }
    $record
}
[IO.File]::WriteAllText((Join-Path $run 'images.verified.json'), (@{services = $resolved} | ConvertTo-Json -Depth 8))
$evidence | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $lab 'evidence/image-provenance.json') -Encoding utf8
