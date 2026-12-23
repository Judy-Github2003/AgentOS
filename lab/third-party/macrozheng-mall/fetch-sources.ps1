[CmdletBinding()]
param([string] $LabDirectory = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\mall-023")

$ErrorActionPreference = 'Stop'
$source = Join-Path ([IO.Path]::GetFullPath($LabDirectory)) 'source'
New-Item -ItemType Directory -Force -Path $source | Out-Null
$repos = @(
    @{name='mall'; commit='dcaa93b3150352e5044708d7211b5bed0af4509f'; sha256='7d75244cc8a657f730f7fee7a28107fc7c5a08f85d25837d52bc83aad3ec68a7'},
    @{name='mall-admin-web'; commit='81fc17e5a19f452bd854b106a9d59fa1ed5c7eac'; sha256='a7b85e103d088d2101ebbc78ad961b1df1b6581c725030455d111810f32e026c'},
    @{name='mall-app-web'; commit='b1eb3cde1d74fbf62e72195bafd9322c8149f4c8'; sha256='b4c36629380315f255be3e7011b3428ea501e65b0c397ba6d9efc6f280fbb161'}
)

$receipts = foreach ($entry in $repos) {
    $name = $entry.name
    $revision = $entry.commit
    $local = Join-Path $source $name
    $origin = "https://github.com/macrozheng/$name.git"
    if (!(Test-Path -LiteralPath $local)) {
        & git init --quiet $local
        if ($LASTEXITCODE -ne 0) { throw "Could not initialize $name." }
        & git -C $local remote add origin $origin
        if ($LASTEXITCODE -ne 0) { throw "Could not configure origin for $name." }
    }
    if ((& git -C $local remote get-url origin) -cne $origin) { throw "Unexpected Git origin for $name." }
    $actual = & git -C $local rev-parse --verify HEAD 2>$null
    if ($actual -cne $revision) {
        if ($actual -and (@(& git -C $local status --porcelain)).Count) { throw "Local changes exist in $name." }
        & git -C $local fetch --no-tags --depth=1 origin $revision
        if ($LASTEXITCODE -ne 0) { throw "Could not fetch $name at $revision." }
        & git -C $local checkout --detach --quiet $revision
        if ($LASTEXITCODE -ne 0 -or (& git -C $local rev-parse HEAD) -cne $revision) { throw "Could not check out $name at $revision." }
    }
    $url = "https://codeload.github.com/macrozheng/$name/tar.gz/$revision"
    $archive = Join-Path $source "$name-$revision.tar.gz"
    if (!(Test-Path -LiteralPath $archive)) {
        Invoke-WebRequest -Uri $url -TimeoutSec 180 -OutFile "$archive.part"
        if ((Get-FileHash -LiteralPath "$archive.part").Hash -ine $entry.sha256) { throw "Unexpected archive bytes for $name." }
        Move-Item -LiteralPath "$archive.part" -Destination $archive
    }
    $hash = (Get-FileHash -LiteralPath $archive).Hash.ToLowerInvariant()
    if ($hash -cne $entry.sha256) { throw "Cached archive checksum failed for $name." }
    [ordered]@{ repo=$origin; commit=$revision; archiveUrl=$url; archiveSha256=$hash; bytes=(Get-Item -LiteralPath $archive).Length; license='Apache-2.0' }
}
$receipts | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $source 'sources.provenance.json') -Encoding utf8
$receipts | ForEach-Object { Write-Output "$($_.repo) $($_.commit) $($_.archiveSha256)" }
