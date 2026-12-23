[CmdletBinding()]
param(
    [string] $LabDirectory = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\mall-023",
    [ValidateSet('Prepare','Dependencies','Admin','Start','Status')] [string] $Action = 'Start',
    [ValidatePattern('^$|^http://(?:[0-9]{1,3}\.){3}[0-9]{1,3}:[0-9]{1,5}$')] [string] $RegistryProxy = '',
    [switch] $ReliabilityLab,
    [switch] $HardeningLab,
    [string] $ArtifactSource = ''
)

$ErrorActionPreference = 'Stop'
if ($HardeningLab -and $ReliabilityLab) { throw 'Choose one explicit lab generation.' }
$distro = if ($HardeningLab) { 'AgentOS-Mall-Hardening-025' } elseif ($ReliabilityLab) { 'AgentOS-Mall-Reliability-024' } else { 'AgentOS-Mall-Lab' }
$project = if ($HardeningLab) { 'agentos-mall-hardening-025' } elseif ($ReliabilityLab) { 'agentos-mall-reliability-024' } else { 'agentos-mall-lab' }
[string[]] $guestOptions = @()
if ($ReliabilityLab) { $guestOptions += '--reliability-024' }
if ($HardeningLab) { $guestOptions += '--hardening-025' }
$env:WSL_UTF8 = '1'
$lab = [IO.Path]::GetFullPath($LabDirectory)
$run = Join-Path $lab 'run'
$source = if (($ReliabilityLab -or $HardeningLab) -and $ArtifactSource) { [IO.Path]::GetFullPath($ArtifactSource) } else { Join-Path $lab 'source' }
if ($HardeningLab -and (Split-Path -Leaf $lab) -cne 'mall-025') { throw 'Hardening lab requires the mall-025 data directory.' }
if ($ReliabilityLab -and (Split-Path -Leaf $lab) -cne 'mall-024') { throw 'Reliability lab requires the mall-024 data directory.' }
$envFile = Join-Path $run 'mall.env'
$registered = @(& wsl.exe --list --quiet | ForEach-Object { $_.Replace([string][char]0, '').Trim() })
if ($LASTEXITCODE -ne 0 -or $registered -cnotcontains $distro) { throw 'Dedicated WSL distro is required.' }
if (!(Test-Path -LiteralPath $envFile)) { throw 'Run prepare.ps1 before starting the project.' }

function Convert-ToGuestPath([string] $Path) {
    $result = (& wsl.exe -d $distro --user root --exec /usr/bin/wslpath -u $Path | Select-Object -Last 1).Trim()
    if ($LASTEXITCODE -ne 0 -or !$result.StartsWith('/mnt/')) { throw 'WSL path translation failed.' }
    $result
}
$repoLinux = Convert-ToGuestPath $PSScriptRoot
$envLinux = Convert-ToGuestPath $envFile
$guestDocker = "$repoLinux/guest-docker.sh"

function Invoke-GuestDocker([string[]] $DockerArgs) {
    & wsl.exe -d $distro --user root --exec /bin/bash $guestDocker @guestOptions @DockerArgs
    if ($LASTEXITCODE -ne 0) { throw "Dedicated Docker command failed ($LASTEXITCODE)." }
}
function Invoke-MallCompose([string[]] $ProjectArgs) {
    $compose = @(
        'compose', '--project-name', $project, '--project-directory', $repoLinux,
        '--env-file', $envLinux, '-f', "$repoLinux/compose.yaml"
    )
    $override = Join-Path $run 'images.verified.json'
    if (($ReliabilityLab -or $HardeningLab) -and (Test-Path -LiteralPath $override -PathType Leaf)) {
        $compose += @('-f', (Convert-ToGuestPath $override))
    }
    Invoke-GuestDocker ($compose + $ProjectArgs)
}
function Sync-Ui([string] $Built, [string] $Private) {
    if (!(Test-Path -LiteralPath (Join-Path $Built 'index.html'))) { throw "Built frontend is missing at $Built." }
    New-Item -ItemType Directory -Path $Private -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'lab-product.png') -Destination $Private -Force
    foreach ($item in (Get-ChildItem -LiteralPath $Built -Force)) {
        Copy-Item -LiteralPath $item.FullName -Destination $Private -Recurse -Force
    }
}


function Sync-Backend([string] $Service) {
    $jar = Join-Path $source "mall\$Service\target\$Service-1.0-SNAPSHOT.jar"
    if (!(Test-Path -LiteralPath $jar)) { throw "Built backend JAR is missing for $Service." }
    $destination = Join-Path $run "$Service.jar"
    if ((Test-Path -LiteralPath $destination) -and
        ((Get-FileHash -LiteralPath $jar).Hash -ceq (Get-FileHash -LiteralPath $destination).Hash)) { return }
    Copy-Item -LiteralPath $jar -Destination $destination
}
function Sync-FrontendArtifacts {
    Sync-Ui (Join-Path $source 'mall-admin-web\dist') (Join-Path $run 'admin-web')
    Sync-Ui (Join-Path $source 'mall-app-web\dist\build\h5') (Join-Path $run 'portal-web')
}
function Wait-Endpoint([int] $Port) {
    $baseUrl = "http://127.0.0.1:$Port"
    $ready = $false
    for ($i=0; $i -lt 45 -and !$ready; $i++) {
        try {
            $health = Invoke-RestMethod -Uri "$baseUrl/api/actuator/health" -NoProxy -TimeoutSec 3
            $ready = $health.status -ceq 'UP'
        } catch { Start-Sleep -Seconds 2 }
        if (!$ready) { Start-Sleep -Milliseconds 500 }
    }
    if (!$ready) { throw "Application did not reach UP at $baseUrl." }
    $frontend = Invoke-WebRequest -Uri "$baseUrl/" -NoProxy -TimeoutSec 6
    if ($frontend.StatusCode -ne 200) { throw "Frontend failed at $baseUrl." }
    Write-Output "$baseUrl frontend=200 backend=UP"
}
$ports = @{}
foreach ($line in Get-Content -LiteralPath $envFile) {
    if ($line -match '^MALL_(ADMIN|PORTAL)_PORT=([0-9]+)$') {
        $ports[$Matches[1]] = [int]$Matches[2]
    }
}
if ($ports.Count -ne 2) { throw 'Incomplete private port configuration.' }

if ($RegistryProxy) { Invoke-GuestDocker @('start', $RegistryProxy) } else { Invoke-GuestDocker @('start') }
switch ($Action) {
    'Prepare' {
        Invoke-MallCompose @('config', '--images')
    }
    'Dependencies' {
        if ((!$ReliabilityLab -and !$HardeningLab) -or !(Test-Path -LiteralPath (Join-Path $run 'images.verified.json') -PathType Leaf)) {
            Invoke-MallCompose @('pull', 'mysql', 'redis', 'mongo', 'rabbitmq', 'mall-admin', 'web')
        }
        Invoke-MallCompose @('up', '-d', '--pull', 'never', '--wait', '--wait-timeout', '180', 'mysql', 'redis', 'mongo', 'rabbitmq')
    }
    'Admin' {
        Sync-Backend 'mall-admin'
        Sync-FrontendArtifacts
        Invoke-MallCompose @('up', '-d', '--no-deps', '--pull', 'never', 'mall-admin', 'web')
        Wait-Endpoint $ports.ADMIN
    }
    'Start' {
        Sync-Backend 'mall-admin'
        Sync-Backend 'mall-portal'
        Sync-FrontendArtifacts
        Invoke-MallCompose @('up', '-d', '--pull', 'never', '--wait', '--wait-timeout', '185')
        Wait-Endpoint $ports.ADMIN
        Wait-Endpoint $ports.PORTAL
    }
    'Status' {
        Invoke-MallCompose @('ps')
    }
}
