[CmdletBinding()]
param(
    [string] $LabDirectory = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\mall-023",
    [ValidateRange(1024,65535)] [int] $AdminPort = 18837,
    [ValidateRange(1024,65535)] [int] $PortalPort = 18838,
    [switch] $ReliabilityLab,
    [switch] $HardeningLab,
    [string] $ArtifactSource = ""
)

$ErrorActionPreference = 'Stop'
if ($HardeningLab -and $ReliabilityLab) { throw 'Choose one explicit lab generation.' }
$distro = if ($HardeningLab) { 'AgentOS-Mall-Hardening-025' } elseif ($ReliabilityLab) { 'AgentOS-Mall-Reliability-024' } else { 'AgentOS-Mall-Lab' }
$env:WSL_UTF8 = '1'
$lab = [IO.Path]::GetFullPath($LabDirectory)
$run = Join-Path $lab 'run'
$source = if (($ReliabilityLab -or $HardeningLab) -and $ArtifactSource) { [IO.Path]::GetFullPath($ArtifactSource) } else { Join-Path $lab 'source' }
if ($HardeningLab -and (Split-Path -Leaf $lab) -cne 'mall-025') { throw 'Hardening lab requires the mall-025 data directory.' }
if ($ReliabilityLab -and (Split-Path -Leaf $lab) -cne 'mall-024') { throw 'Reliability lab requires the mall-024 data directory.' }
if ($AdminPort -eq $PortalPort) { throw 'Choose separate admin and storefront ports.' }

$pins = @{
    'mall' = 'dcaa93b3150352e5044708d7211b5bed0af4509f'
    'mall-admin-web' = '81fc17e5a19f452bd854b106a9d59fa1ed5c7eac'
    'mall-app-web' = 'b1eb3cde1d74fbf62e72195bafd9322c8149f4c8'
}
foreach ($repo in $pins.Keys) {
    $head = & git -C (Join-Path $source $repo) rev-parse HEAD
    if ($LASTEXITCODE -ne 0 -or $head -cne $pins[$repo]) { throw "Pinned source verification failed for $repo." }
}
$registered = @(& wsl.exe --list --quiet | ForEach-Object { $_.Replace([string][char]0, '').Trim() })
if ($LASTEXITCODE -ne 0 -or $registered -cnotcontains $distro) { throw 'Dedicated WSL distro is required.' }

New-Item -ItemType Directory -Path $run -Force | Out-Null
$linuxRun = (& wsl.exe -d $distro --user root --exec /usr/bin/wslpath -u $run | Select-Object -Last 1).Trim()
if ($LASTEXITCODE -ne 0 -or $linuxRun -notmatch '^/mnt/[a-z]/[A-Za-z0-9._+/-]+$') { throw 'Invalid private bind mount path.' }
function Install-GuestReaderConfig {
    & wsl.exe -d $distro --user root --exec /usr/bin/install -D -m 0600 "$linuxRun/mysql-audit.cnf" /opt/agentos-mall/credentials/mysql-audit.cnf
    if ($LASTEXITCODE -ne 0) { throw 'Could not stage the reader configuration on guest ext4.' }
}
$privateEnv = Join-Path $run 'mall.env'
if (Test-Path -LiteralPath $privateEnv) {
    Install-GuestReaderConfig
    Write-Output 'Private Mall credentials already exist. Reusing the same isolated schema and service settings.'
    return
}
$existing = Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object { $_.LocalPort -in @($AdminPort, $PortalPort) }
if ($existing) { throw 'A selected loopback port is already in use.' }
$init = Join-Path $run 'mysql-init'
New-Item -ItemType Directory -Path $init -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $source 'mall\document\sql\mall.sql') -Destination (Join-Path $init '00-upstream.sql')

function New-TestSecret([int] $Bytes) {
    $buffer = [System.Security.Cryptography.RandomNumberGenerator]::GetBytes($Bytes)
    [Convert]::ToHexString($buffer).ToLowerInvariant()
}
$secrets = [ordered]@{
    MALL_PRIVATE_RUN = $linuxRun
    MALL_ADMIN_PORT = $AdminPort
    MALL_PORTAL_PORT = $PortalPort
    MALL_ROOT_DB_PASSWORD = New-TestSecret 24
    MALL_APP_DB_PASSWORD = New-TestSecret 24
    MALL_REDIS_PASSWORD = New-TestSecret 24
    MALL_MONGO_PASSWORD = New-TestSecret 24
    MALL_RABBIT_PASSWORD = New-TestSecret 24
    MALL_ADMIN_JWT_SECRET = New-TestSecret 48
    MALL_PORTAL_JWT_SECRET = New-TestSecret 48
}
$auditPassword = New-TestSecret 24
@"
REVOKE ALL PRIVILEGES, GRANT OPTION FROM 'mall_app'@'%';
GRANT SELECT, INSERT, UPDATE, DELETE ON mall.* TO 'mall_app'@'%';
CREATE USER 'mall_audit'@'%' IDENTIFIED BY '$auditPassword';
GRANT SELECT ON mall.* TO 'mall_audit'@'%';
"@ | Set-Content -LiteralPath (Join-Path $init '20-least-privilege.sql') -Encoding utf8
@"
[client]
host=127.0.0.1
user=mall_audit
password=$auditPassword
database=mall
protocol=tcp
"@ | Set-Content -LiteralPath (Join-Path $run 'mysql-audit.cnf') -Encoding utf8
@"
bind 0.0.0.0
protected-mode yes
appendonly yes
maxmemory 40mb
requirepass $($secrets.MALL_REDIS_PASSWORD)
"@ | Set-Content -LiteralPath (Join-Path $run 'redis.conf') -Encoding utf8
$secrets.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" } | Set-Content -LiteralPath $privateEnv -Encoding utf8
Install-GuestReaderConfig
Write-Output "Prepared private files at $run"
