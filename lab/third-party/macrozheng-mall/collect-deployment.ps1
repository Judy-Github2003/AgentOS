[CmdletBinding()]
param([string] $LabDirectory = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\mall-023")

$ErrorActionPreference = 'Stop'
$env:WSL_UTF8 = '1'
$distro = 'AgentOS-Mall-Lab'
$base = [IO.Path]::GetFullPath($LabDirectory)
$evidence = Join-Path $base 'evidence'
New-Item -ItemType Directory -Force -Path $evidence | Out-Null
$registered = @(& wsl.exe --list --quiet | ForEach-Object { $_.Replace([string][char]0, '').Trim() })
if ($LASTEXITCODE -ne 0 -or $registered -cnotcontains $distro) { throw 'Dedicated WSL distro is required.' }
function Read-MallDocker([string[]] $DockerArgs) {
    $rows = @(& wsl.exe -d $distro --user root --exec /usr/bin/docker --host=unix:///run/agentos-mall/docker.sock @DockerArgs)
    if ($LASTEXITCODE -ne 0) { throw 'Dedicated Docker evidence query failed.' }
    $rows
}
$root = Read-MallDocker @('info','--format','{{.DockerRootDir}}')
if ($root -cne '/var/lib/agentos-mall/docker') { throw 'Unexpected Docker data root.' }
$project = 'label=com.docker.compose.project=agentos-mall-lab'
$services = @(Read-MallDocker @('ps','--all','--filter',$project,'--format','{{json .}}') | ForEach-Object { $_ | ConvertFrom-Json })
$checkouts = @(Get-Content -LiteralPath (Join-Path $base 'source\sources.provenance.json') -Raw | ConvertFrom-Json)
$artifacts = @(
    'source\mall\mall-admin\target\mall-admin-1.0-SNAPSHOT.jar'
    'source\mall\mall-portal\target\mall-portal-1.0-SNAPSHOT.jar'
    'source\mall-admin-web\package-lock.json'
    'source\mall-app-web\package-lock.json'
    'run\portal-web\lab-product.png'
)
$paths = foreach ($entry in $artifacts) {
    $file = Join-Path $base $entry
    [ordered]@{ file=$entry; sha256=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant(); bytes=(Get-Item -LiteralPath $file).Length }
}
$ports = foreach ($line in Get-Content -LiteralPath (Join-Path $base 'run\mall.env')) {
    if ($line -match '^MALL_(ADMIN|PORTAL)_PORT=([0-9]+)$') {
        [ordered]@{ name=$Matches[1]; port=[int]$Matches[2] }
    }
}
$probes = foreach ($entry in $ports) {
    $local = "http://127.0.0.1:$($entry.port)"
    $frontend = Invoke-WebRequest -Uri "$local/" -NoProxy -TimeoutSec 8
    $backend = Invoke-RestMethod -Uri "$local/api/actuator/health" -NoProxy -TimeoutSec 8
    [ordered]@{ name=$entry.name; endpoint=$local; frontendStatus=$frontend.StatusCode; runtimeStatus=$backend.status }
}
$libs = [ordered]@{
    mysql='GPL-2.0; vendor image includes components with separate notices'
    redis='RSALv2 OR SSPL-1.0 for Redis 7.4'
    mongo='SSPL-1.0 for MongoDB server'
    rabbitmq='MPL-2.0 for RabbitMQ server'
    'eclipse-temurin'='GPL-2.0-only WITH Classpath-exception-2.0 for OpenJDK'
    nginx='BSD-2-Clause for Nginx'
}
$images = @(Read-MallDocker @('image','ls','--digests','--format','{{json .}}') | ForEach-Object {
    $image = $_ | ConvertFrom-Json
    $image | Add-Member -NotePropertyName ComponentLicense -NotePropertyValue $libs[$image.Repository]
    $image
})
$report = [ordered]@{
    checkedAt=(Get-Date).ToString('o')
    distro=$distro
    dockerRoot=$root
    socket='/run/agentos-mall/docker.sock'
    project='agentos-mall-lab'
    services=$services
    networks=@(Read-MallDocker @('network','ls','--filter',$project,'--format','{{.Name}}'))
    volumes=@(Read-MallDocker @('volume','ls','--filter',$project,'--format','{{.Name}}'))
    images=$images
    sourceCheckouts=$checkouts
    builds=$paths
    health=$probes
    paymentMode='local-simulation'
}
$report | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath (Join-Path $evidence 'deployment.json') -Encoding utf8
$probes | ConvertTo-Json
