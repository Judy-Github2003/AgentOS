[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $OutputDirectory,
    [Parameter(Mandatory)][string] $MallEvidence,
    [Parameter(Mandatory)][string] $MallRegistry,
    [string] $MallSourceRoot,
    [string] $CargoExecutable = 'cargo',
    [string] $RustupToolchain,
    [string] $ReleaseVersion = '0.2.4',
    [string] $Target = 'x86_64-pc-windows-gnullvm'
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$out = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $out) { throw 'Choose a fresh release provenance output directory.' }
[void][IO.Directory]::CreateDirectory($out)
$incomplete = Join-Path $out 'INCOMPLETE'
[IO.File]::WriteAllText($incomplete,'Release provenance in progress.')
$encoding = [Text.UTF8Encoding]::new($false)

function Read-Json([string] $Path) {
    [IO.File]::ReadAllText($Path) | ConvertFrom-Json -AsHashtable
}
function Write-Json([string] $Name, $Data) {
    $json = $Data | ConvertTo-Json -Depth 64
    [IO.File]::WriteAllText((Join-Path $out $Name), $json + [char]10, $encoding)
}
function Get-Sha256([string] $Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}
function Safe-Source([string] $Text) {
    if (!$Text) { return $null }
    $candidate = $Text -replace '^(registry|sparse|git)\+', ''
    $uri = $null
    if ([uri]::TryCreate($candidate, [UriKind]::Absolute, [ref]$uri) -and
        $uri.Scheme -in @('https', 'http') -and !$uri.UserInfo -and !$uri.Query) {
        return $Text
    }
    return $null
}
function Get-DockerArchiveConfig([string] $Archive, [string] $ConfigEntry) {
    $stream = [IO.File]::OpenRead($Archive)
    $reader = [System.Formats.Tar.TarReader]::new($stream, $true)
    try {
        while ($entry = $reader.GetNextEntry()) {
            if (($entry.Name -replace '^\./', '') -ceq $ConfigEntry -and $entry.DataStream) {
                return 'sha256:' + [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($entry.DataStream)).ToLowerInvariant()
            }
        }
        throw "The Docker archive lacks its declared config entry: $ConfigEntry"
    } finally {
        $reader.Dispose()
        $stream.Dispose()
    }
}
function Get-CargoLockDigests([string] $LockPath) {
    $digest = @{}
    foreach ($part in [regex]::Split([IO.File]::ReadAllText($LockPath), '(?m)^\[\[package\]\]\r?$')) {
        $name = [regex]::Match($part, '(?m)^name = "([^"]+)"').Groups[1].Value
        $version = [regex]::Match($part, '(?m)^version = "([^"]+)"').Groups[1].Value
        $source = [regex]::Match($part, '(?m)^source = "([^"]+)"').Groups[1].Value
        $sha = [regex]::Match($part, '(?m)^checksum = "([0-9a-f]{64})"').Groups[1].Value
        if ($name -and $version -and $source -and $sha) {
            $digest["$name|$version|$source"] = $sha
        }
    }
    $digest
}

$crates = @(
    @{ path='offline/studio'; artifacts=@('AgentOS-Studio.exe') }
    @{ path='offline/host'; artifacts=@('agentos.exe','agentosd.exe') }
    @{ path='pilot/gateway'; artifacts=@('agentos-pilotd.exe','mall/agentos-pilotd.exe') }
    @{ path='adapters/mall-023'; artifacts=@('mall/agentos-mall-adapter.exe') }
    @{ path='pilot/acp-generator'; artifacts=@('agentos-acp-generator.exe') }
)
$rust = @(foreach ($crate in $crates) {
    $manifest = Join-Path $repo ($crate.path + '/Cargo.toml')
    $lock = Join-Path $repo ($crate.path + '/Cargo.lock')
    $argsForCargo = @()
    if ($RustupToolchain) { $argsForCargo += $RustupToolchain }
    $argsForCargo += @('metadata','--format-version','1','--locked','--filter-platform',$Target,'--manifest-path',$manifest)
    $raw = & $CargoExecutable @argsForCargo
    if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed in $($crate.path)." }
    $data = ($raw -join [char]10) | ConvertFrom-Json -AsHashtable
    $byId = @{}
    foreach ($item in $data.packages) { $byId[$item.id] = $item }
    $root = $byId[$data.resolve.root]
    $node = $data.resolve.nodes | Where-Object id -CEQ $root.id
    $direct = @($node.deps | ForEach-Object {
        $package = $byId[$_.pkg]
        [ordered]@{
            name=$package.name; version=$package.version; license=$package.license
            licenseFile=if ($package.license_file) { Split-Path $package.license_file -Leaf }
            dependencyKinds=@($_.dep_kinds | ForEach-Object { if ($_.kind) { $_.kind } else { 'normal' } } | Sort-Object -Unique)
        }
    } | Sort-Object { $_.name }, { $_.version })
    $digests = Get-CargoLockDigests $lock
    $packages = @($data.packages | Where-Object id -CNE $root.id | Sort-Object name,version | ForEach-Object {
        [ordered]@{
            name=$_.name; version=$_.version; license=$_.license
            licenseFile=if ($_.license_file) { Split-Path $_.license_file -Leaf }
            registrySha256=$digests["$($_.name)|$($_.version)|$($_.source)"]
            source=Safe-Source $_.source
            repository=Safe-Source $_.repository
        }
    })
    [ordered]@{
        crate=$root.name; crateVersion=$root.version; projectLicense=$root.license; artifacts=$crate.artifacts
        manifest=$crate.path + '/Cargo.toml'; cargoLockSha256=Get-Sha256 $lock
        directDependencies=$direct; resolvedDependencies=$packages
        missingDependencyLicenseCount=@($packages | Where-Object { !$_.license -and !$_.licenseFile }).Count
        missingDirectLicenseCount=@($direct | Where-Object { !$_.license -and !$_.licenseFile }).Count
    }
})
Write-Json 'rust-sbom.json' ([ordered]@{
    format='agentos-release-provenance-v1'
    entryScope='Cargo metadata includes build/dev and resolved platform dependencies; not binary-level linkage analysis'
    target=$Target; crates=$rust
})

$npmSets = @(
    @{ scope='Studio UI'; projectDirectory=Join-Path $repo 'offline/ui'; appliesTo='Studio UI workspace and embedded frontend build' }
    @{ scope='Browser Pack'; projectDirectory=Join-Path $repo 'pilot/browser'; appliesTo='Browser npm package lock' }
)
if ($MallSourceRoot) {
    foreach ($part in @('mall-admin-web','mall-app-web')) {
        $npmSets += @{ scope=$part; projectDirectory=Join-Path $MallSourceRoot $part; appliesTo='Frozen Mall reference checkout lock; lab build inputs' }
    }
}
$npm = @(foreach ($p in $npmSets) {
    $lockPath = Join-Path $p.projectDirectory 'package-lock.json'
    $lock = Read-Json $lockPath
    $project = Read-Json (Join-Path $p.projectDirectory 'package.json')
    $resolved = @(foreach ($key in $lock.packages.Keys) {
        if (!$key) { continue }
        $entry = $lock.packages[$key]
        $packageName = ($key -split 'node_modules/')[-1]
        [ordered]@{
            name=$packageName; version=$entry.version; path=$key; license=$entry.license
            integrity=$entry.integrity; source=Safe-Source $entry.resolved
            dev=($entry.dev -eq $true); optional=($entry.optional -eq $true)
        }
    })
    $direct = @($resolved | Where-Object { $_.path -ceq "node_modules/$($_.name)" -and
        ( ($project.dependencies -and $project.dependencies.Contains($_.name)) -or
          ($project.devDependencies -and $project.devDependencies.Contains($_.name)) ) })
    [ordered]@{
        packageSet=$p.scope; appliesTo=$p.appliesTo; version=$project.version
        packageLockSha256=Get-Sha256 $lockPath
        directDependencies=$direct; resolvedDependencies=$resolved
        missingLicenseCount=@($resolved | Where-Object { !$_.license }).Count
        missingIntegrityCount=@($resolved | Where-Object { !$_.integrity }).Count
    }
})
Write-Json 'npm-sbom.json' ([ordered]@{
    format='agentos-release-provenance-v1'
    entryScope='Published lock metadata including optional build platforms; not binary-level linkage analysis'
    packageSets=$npm
})

$toolLockPath=Join-Path $repo 'offline/studio/environment/installers.json'
$toolLock=Read-Json $toolLockPath
$catalogPath=Join-Path $repo 'offline/studio/environment/catalog.json'
$browserPath=Join-Path $repo 'pilot/browser/versions.json'
$toolchain=@(foreach ($component in $toolLock.components) {
    if (!(Safe-Source $component.source) -or $component.sha256 -notmatch '^[a-f0-9]{64}$') {
        throw "Toolchain lock has an unrecognized source or SHA-256: $($component.componentId)"
    }
    [ordered]@{
        id=$component.componentId; publisher=$component.publisher; version=$component.version; license=$component.license
        source=Safe-Source $component.source; sha256=$component.sha256
        checksumSource=Safe-Source $component.checksumSource; architecture=$component.architecture
        postCheck=$component.postCheck
    }
})
Write-Json 'toolchain-provenance.json' ([ordered]@{
    format='agentos-release-provenance-v1'; dataStatus='Manifest declarations; actual downloads and installations use separate receipts'
    platform=$toolLock.platform; manifestSha256=Get-Sha256 $toolLockPath; catalogSha256=Get-Sha256 $catalogPath
    rustupVersion=$toolLock.rustupVersion; rustToolchain=$toolLock.rustToolchain; rustManifestSha256=$toolLock.rustManifestSha256
    entries=$toolchain; browserPackLock=Read-Json $browserPath; browserLockSha256=Get-Sha256 $browserPath
})

$licensing = [ordered]@{
    'eclipse-temurin'=@{ declaration='GPL-2.0-only WITH Classpath-exception-2.0'; source='https://github.com/adoptium/jdk17u/blob/jdk-17.0.19%2B10/LICENSE' }
    'mongo'=@{ declaration='SSPL-1.0 (MongoDB Community Server)'; source='https://github.com/mongodb/mongo/blob/r4.4.29/LICENSE-Community.txt' }
    'mysql'=@{ declaration='GPLv2 (MySQL Community Server)'; source='https://docs.oracle.com/cd/E17952_01/mysqld-5.7-license-gpl-en/licensing-information.html' }
    'nginx'=@{ declaration='BSD-2-Clause (nginx upstream)'; source='https://github.com/nginx/nginx/blob/release-1.29.8/LICENSE' }
    'rabbitmq'=@{ declaration='MPL-2.0 for the server/packaging and Apache-2.0 for select OCF files'; source='https://raw.githubusercontent.com/rabbitmq/rabbitmq-server/v3.9.11/LICENSE' }
    'redis'=@{ declaration='RSALv2 OR SSPLv1 (Redis 7.4)'; source='https://redis.io/legal/licenses/' }
}
$seen = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
$imageReceiptPath = Join-Path $MallEvidence 'image-provenance.json'
$images = @(foreach ($receipt in (Read-Json $imageReceiptPath)) {
    $match = [regex]::Match($receipt.source, '^docker\.io/library/([a-z-]+):([^@]+)@sha256:([a-f0-9]{64})$')
    if (!$match.Success -or $receipt.config -notmatch '^sha256:[a-f0-9]{64}$' -or $receipt.sha256 -notmatch '^[a-f0-9]{64}$') {
        throw "An OCI receipt is missing a pinned source or digest."
    }
    $name = $match.Groups[1].Value
    if (!$licensing.Contains($name) -or !$seen.Add($name)) { throw "Unexpected or duplicate Mall image $name." }
    $downloadReceipt=Read-Json (Join-Path $MallRegistry "$name.json")
    if ($downloadReceipt.source -cne $receipt.source -or $downloadReceipt.config -cne $receipt.config -or
        $downloadReceipt.sha256 -cne $receipt.sha256) { throw "Local registry receipt mismatch in $name." }
    $tar = Join-Path $MallRegistry "$name.tar"
    $tarSha = Get-Sha256 $tar
    if ($tarSha -cne $receipt.sha256) { throw "Image tar SHA-256 mismatch in $name." }
    $configSha = Get-DockerArchiveConfig $tar $receipt.config
    if ($configSha -cne $receipt.config) { throw "Image config SHA-256 mismatch in $name." }
    [ordered]@{
        name=$name; tag=$match.Groups[2].Value; source=$receipt.source
        sourceManifestDigest='sha256:' + $match.Groups[3].Value; imageConfigDigest=$receipt.config
        archiveBytes=(Get-Item -LiteralPath $tar).Length; archiveSha256=$tarSha; archiveHashRecomputed=$true
        configHashRecomputed=$true
        upstreamComponentLicense=$licensing[$name].declaration; upstreamLicenseSource=$licensing[$name].source
        fullImageLayerLicenseAudit='Not performed'
    }
})
if ($images.Count -ne $licensing.Count) { throw 'The pinned Mall image set is incomplete.' }
Write-Json 'mall-oci-provenance.json' ([ordered]@{
    format='agentos-release-provenance-v1'; localReceiptSha256=Get-Sha256 $imageReceiptPath; images=$images
})
if ($MallSourceRoot) {
    $origin = Join-Path $MallSourceRoot 'sources.provenance.json'
    $sources = @(foreach ($receipt in (Read-Json $origin)) {
        if ($receipt.repo -notmatch '^https://github\.com/macrozheng/(mall|mall-admin-web|mall-app-web)\.git$' -or
            $receipt.commit -notmatch '^[a-f0-9]{40}$' -or $receipt.archiveSha256 -notmatch '^[a-f0-9]{64}$') {
            throw 'Invalid Mall reference source receipt.'
        }
        $name = ($receipt.repo -split '/')[-1] -replace '\.git$', ''
        $archive = Join-Path $MallSourceRoot "$name-$($receipt.commit).tar.gz"
        if ((Get-Sha256 $archive) -cne $receipt.archiveSha256) { throw "Mall source archive SHA-256 mismatch: $name" }
        [ordered]@{
            name=$name; repository=Safe-Source $receipt.repo; commit=$receipt.commit;
            sourceArchive=Safe-Source $receipt.archiveUrl; sourceArchiveSha256=$receipt.archiveSha256
            sourceArchiveHashRecomputed=$true; license=$receipt.license
        }
    })
    if ($sources.Count -ne 3 -or @($sources.name | Sort-Object -Unique).Count -ne 3) {
        throw 'All three distinct Mall pinned source receipts are required.'
    }
    Write-Json 'mall-source-provenance.json' ([ordered]@{
        format='agentos-release-provenance-v1'; scope="Frozen 0.2.3 source references reused by the $ReleaseVersion lab"; sources=$sources
    })
}
Remove-Item -LiteralPath $incomplete
Write-Output "Provenance verified for $($rust.Count) Rust crate groups, $($npm.Count) npm lock sets, $($toolchain.Count) Windows toolchain locks and $($images.Count) Mall image archives."
