[CmdletBinding()]
param([string] $LabDirectory = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\mall-023")

$ErrorActionPreference = 'Stop'
$run = Join-Path ([IO.Path]::GetFullPath($LabDirectory)) 'run'
$target = Join-Path $run 'browser-credentials.json'
if (Test-Path -LiteralPath $target) {
    Write-Output "Synthetic browser credentials already exist at $target"
    return
}
$settings = @{}
foreach ($line in Get-Content -LiteralPath (Join-Path $run 'mall.env')) {
    if ($line -match '^MALL_(ADMIN|PORTAL)_PORT=([0-9]+)$') {
        $settings[$Matches[1]] = [int]$Matches[2]
    }
}
if (!$settings.ADMIN -or !$settings.PORTAL) { throw 'Private ports unavailable.' }
$admin = "http://127.0.0.1:$($settings.ADMIN)"
$portal = "http://127.0.0.1:$($settings.PORTAL)"

function Invoke-Admin([string] $Method, [string] $Path, $Body = $null, [string] $Token = '') {
    if ($Path -notmatch '^/admin/(?:login|register|list\?keyword=admin&pageNum=1&pageSize=100|role/[0-9]+|role/update)$') { throw 'Unexpected bootstrap route.' }
    $request = @{ Uri = "$admin/api$Path"; Method=$Method; NoProxy=$true; TimeoutSec=12 }
    if ($Token) { $request.Headers = @{ Authorization=$Token } }
    if ($null -ne $Body) {
        $request.Body = $Body
        if ($Body -is [string]) { $request.ContentType = 'application/json' }
    }
    $reply = Invoke-RestMethod @request
    if ($reply.code -ne 200) { throw "Mall admin bootstrap failed at $Path (application code $($reply.code))." }
    $reply.data
}

$seedPassword = $env:AGENTOS_MALL_SEED_PASSWORD
if (!$seedPassword) { throw 'Provide the pinned upstream seed admin password in the current process environment.' }
$seed = Invoke-Admin POST '/admin/login' (@{ username='admin'; password=$seedPassword } | ConvertTo-Json -Compress)
$seedToken = "$($seed.tokenHead)$($seed.token)"
$directory = Invoke-Admin GET '/admin/list?keyword=admin&pageNum=1&pageSize=100' -Token $seedToken
$identity = @($directory.list | Where-Object username -CEQ 'admin')
if ($identity.Count -ne 1 -or $identity[0].id -notmatch '^[1-9][0-9]*$') { throw 'Seed administrator ID could not be read back.' }
$seedId = $identity[0].id
$roles = @(Invoke-Admin GET "/admin/role/$seedId" -Token $seedToken | ForEach-Object id)
if (!$roles.Count -or $roles.Where({$_ -notmatch '^[1-9][0-9]*$'}).Count) { throw 'Seed administrator role unavailable.' }

$login = 'agentos_lab_' + [Convert]::ToHexString([System.Security.Cryptography.RandomNumberGenerator]::GetBytes(4)).ToLowerInvariant()
$pass = [Convert]::ToHexString([System.Security.Cryptography.RandomNumberGenerator]::GetBytes(20)).ToLowerInvariant()
$profile = Invoke-Admin POST '/admin/register' (@{
    username=$login; password=$pass; nickName='AgentOS Mall Lab'
    email="$login@example.invalid"; note='Synthetic isolated Mall lab account'
} | ConvertTo-Json -Compress) $seedToken
if ($profile.id -notmatch '^[1-9][0-9]*$') { throw 'Missing new administrator ID.' }
Invoke-Admin POST '/admin/role/update' @{ adminId=[string]$profile.id; roleIds=($roles -join ',') } $seedToken | Out-Null
$verified = Invoke-Admin POST '/admin/login' (@{ username=$login; password=$pass } | ConvertTo-Json -Compress)
if (!$verified.token) { throw 'Synthetic administrator verification failed.' }
[ordered]@{
    adminUrl=$admin
    storefrontUrl=$portal
    adminUsername=$login
    adminPassword=$pass
    paymentMode='local-simulation'
} | ConvertTo-Json | Set-Content -LiteralPath $target -Encoding utf8
Write-Output "Synthetic browser credentials at $target"
