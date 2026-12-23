[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $ProvenanceDirectory,
    [Parameter(Mandatory)][string] $BinaryDirectory,
    [Parameter(Mandatory)][string] $AdvancedEvidenceDirectory,
    [Parameter(Mandatory)][string] $OutputDirectory,
    [string] $ReleaseVersion = '0.2.5',
    [switch] $Candidate
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$inputs = (Resolve-Path -LiteralPath $ProvenanceDirectory).Path
$bin = (Resolve-Path -LiteralPath $BinaryDirectory).Path
$adv = (Resolve-Path -LiteralPath $AdvancedEvidenceDirectory).Path
$out = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $out) { throw 'Choose a fresh SBOM output directory.' }
if (Test-Path -LiteralPath (Join-Path $inputs 'INCOMPLETE')) {
    throw 'The source provenance run is incomplete.'
}
$commit = (& git -C $repo rev-parse HEAD)
if ($LASTEXITCODE -or $commit -cnotmatch '^[0-9a-f]{40}$') { throw 'Repository commit unavailable.' }
$tree = (& git -C $repo rev-parse 'HEAD^{tree}')
if ($LASTEXITCODE -or $tree -cnotmatch '^[0-9a-f]{40}$') { throw 'Repository tree unavailable.' }
$status = @(& git -C $repo status --porcelain)
if ($LASTEXITCODE) { throw 'Repository status unavailable.' }
if (!$Candidate -and $status.Count) { throw 'The release SBOM must bind a clean source tree.' }
[void][IO.Directory]::CreateDirectory($out)
$incomplete=Join-Path $out 'INCOMPLETE'
[IO.File]::WriteAllText($incomplete,'Release inventory in progress.')
$utf8 = [Text.UTF8Encoding]::new($false)
$components = [Collections.Generic.Dictionary[string,object]]::new([StringComparer]::Ordinal)
$dependencies = [Collections.Generic.Dictionary[string,object]]::new([StringComparer]::Ordinal)

function Read-Json([string] $Path) {
    [IO.File]::ReadAllText($Path) | ConvertFrom-Json -AsHashtable
}
function Write-Json([string] $Name, $Data) {
    [IO.File]::WriteAllText((Join-Path $out $Name), ($Data | ConvertTo-Json -Depth 64) + [char]10, $utf8)
}
function Get-Sha256([string] $Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}
function Get-SafeUrl([string] $Text) {
    if (!$Text) { return $null }
    $uri = $null
    if ([Uri]::TryCreate($Text,[UriKind]::Absolute,[ref]$uri) -and
        $uri.Scheme -eq 'https' -and !$uri.UserInfo -and !$uri.Query) {
        return $uri.AbsoluteUri
    }
    return $null
}
function New-Property([string] $Name, [string] $Value) {
    @{name="agentos:$Name"; value=$Value}
}
function New-Hash([string] $Sha) {
    if ($Sha -cnotmatch '^[a-f0-9]{64}$') { throw 'Invalid SHA-256 in inventory.' }
    @{alg='SHA-256'; content=$Sha}
}
function New-IntegrityHash([string] $Integrity) {
    $match=[regex]::Match($Integrity,'(?:^|\s)sha(1|256|384|512)-([A-Za-z0-9+/=]+)(?:$|\s)')
    if (!$match.Success) { return $null }
    $bits=[int]$match.Groups[1].Value
    $raw=[Convert]::FromBase64String($match.Groups[2].Value)
    if ($bits -ne 1 -and $bits -ne $raw.Length * 8) { throw 'Invalid npm SRI hash length.' }
    if ($bits -eq 1 -and $raw.Length -ne 20) { throw 'Invalid npm SHA-1 SRI hash length.' }
    return @{alg="SHA-$bits"; content=[Convert]::ToHexString($raw).ToLowerInvariant()}
}
function New-Component([string] $Reference, [string] $Type, [string] $Name, [string] $Version) {
    $component=[ordered]@{'bom-ref'=$Reference; type=$Type; name=$Name}
    if ($Version) { $component.version=$Version }
    return $component
}
function Set-DeclaredLicense($Component,[string] $Declaration,[string] $Source) {
    if (!$Declaration) { return }
    $license=[ordered]@{name=$Declaration}
    if ($url=Get-SafeUrl $Source) { $license.url=$url }
    $Component.licenses=@(@{license=$license})
}
function Add-Dependency([string] $Reference, [string[]] $Targets) {
    if ($dependencies.ContainsKey($Reference)) { throw "Duplicate dependency graph node: $Reference" }
    $dependencies.Add($Reference,[ordered]@{ref=$Reference; dependsOn=@($Targets | Sort-Object -Unique)})
}
function Test-SourceInput([string] $Relative,[string] $Hash) {
    if ((Get-Sha256 (Join-Path $repo $Relative)) -cne $Hash) {
        throw "Source provenance predates current input: $Relative"
    }
}
function Get-PackageUrl([string] $Type,[string] $Name,[string] $Version) {
    $encoded=(($Name.Split('/') | ForEach-Object { [Uri]::EscapeDataString($_) }) -join '/')
    "pkg:$Type/$encoded@$([Uri]::EscapeDataString($Version))"
}

$rootRef="agentos:release:$ReleaseVersion"
$metadata=[ordered]@{
    timestamp=[DateTime]::UtcNow.ToString('o')
    lifecycles=@(@{phase='post-build'})
    component=New-Component $rootRef 'application' 'AgentOS MCP Console' $ReleaseVersion
    properties=@(
        (New-Property 'source:commit' $commit),
        (New-Property 'source:tree' $tree),
        (New-Property 'source:state' $(if ($Candidate) {'candidate'} else {'clean'})),
        (New-Property 'coverage' 'Release artifact hashes, Cargo resolved inventory and direct edges, npm lock inventory, and isolated Mall OCI receipts. Binary linkage and full image-layer inventory remain incomplete.')
    )
}
$shipping=[Collections.Generic.List[string]]::new()
$expected=[Collections.Generic.List[string]]::new()
$artifacts=[Collections.Generic.List[object]]::new()
$signatures=[Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
$knownRust=[Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
$rust=Read-Json (Join-Path $inputs 'rust-sbom.json')
foreach ($crate in $rust.crates) {
    $groupRef="agentos:cargo:$($crate.crate)@$($crate.crateVersion)"
    $lock=$crate.manifest -replace 'Cargo\.toml$','Cargo.lock'
    Test-SourceInput $lock $crate.cargoLockSha256
    $group=New-Component $groupRef 'application' $crate.crate $crate.crateVersion
    $group.properties=@(
        (New-Property 'cargo:manifest' $crate.manifest),
        (New-Property 'cargo:lock-sha256' $crate.cargoLockSha256),
        (New-Property 'cargo:resolved-package-count' ([string]$crate.resolvedDependencies.Count))
    )
    Set-DeclaredLicense $group $crate.projectLicense $null
    $components.Add($groupRef,$group)
    foreach ($package in $crate.resolvedDependencies) {
        $purl=Get-PackageUrl 'cargo' $package.name $package.version
        [void]$knownRust.Add($purl)
        if ($components.ContainsKey($purl)) {
            $prior=$components[$purl]
            if ($package.registrySha256 -and $prior.hashes -and
                $prior.hashes[0].content -cne $package.registrySha256) {
                throw "Conflicting Cargo content for $purl"
            }
            continue
        }
        $dep=New-Component $purl 'library' $package.name $package.version
        $dep.purl=$purl
        $dep.properties=@(New-Property 'inventory' 'Cargo resolved package metadata')
        if ($package.registrySha256) { $dep.hashes=@(New-Hash $package.registrySha256) }
        if ($package.licenseFile) { $dep.properties+=New-Property 'license-file' $package.licenseFile }
        if ($url=Get-SafeUrl $package.repository) {
            $dep.externalReferences=@(@{type='vcs'; url=$url})
        }
        Set-DeclaredLicense $dep $package.license $null
        $components.Add($purl,$dep)
    }
    $direct=@($crate.directDependencies | ForEach-Object { Get-PackageUrl 'cargo' $_.name $_.version })
    Add-Dependency $groupRef $direct
    foreach ($relative in $crate.artifacts) {
        if ($relative -cnotmatch '^(?:mall/)?[A-Za-z0-9._-]+\.exe$') {
            throw "Unrecognized release artifact path: $relative"
        }
        $expected.Add($relative)
        $path=Join-Path $bin $relative
        if (!(Test-Path -LiteralPath $path -PathType Leaf)) {
            if ($Candidate) { continue }
            throw "Release artifact missing: $relative"
        }
        $relativeRef="agentos:file:$relative"
        $sha=Get-Sha256 $path
        if (!$signatures.ContainsKey($sha)) {
            $signatures.Add($sha,(Get-AuthenticodeSignature -LiteralPath $path).Status.ToString())
        }
        $binary=New-Component $relativeRef 'file' $relative $crate.crateVersion
        $binary.hashes=@(New-Hash $sha)
        $binary.properties=@(
            (New-Property 'scope' 'shipped'),
            (New-Property 'windows:authenticode' $signatures[$sha]),
            (New-Property 'file:size' ([string](Get-Item -LiteralPath $path).Length))
        )
        $components.Add($relativeRef,$binary)
        Add-Dependency $relativeRef @($groupRef)
        $shipping.Add($relativeRef)
        $artifacts.Add([ordered]@{
            path=$relative; sha256=$sha; authenticode=$signatures[$sha]
            crate=$crate.crate; crateVersion=$crate.crateVersion; cargoLockSha256=$crate.cargoLockSha256
        })
    }
}

$webview='WebView2Loader.dll'
$expected.Add($webview)
$webviewPath=Join-Path $bin $webview
if (Test-Path -LiteralPath $webviewPath -PathType Leaf) {
    $ref="agentos:file:$webview"
    $sha=Get-Sha256 $webviewPath
    $auth=(Get-AuthenticodeSignature -LiteralPath $webviewPath).Status.ToString()
    $version=[Diagnostics.FileVersionInfo]::GetVersionInfo($webviewPath).FileVersion
    $third=New-Component $ref 'file' $webview $version
    $third.hashes=@(New-Hash $sha)
    $third.properties=@((New-Property 'scope' 'shipped'),(New-Property 'windows:authenticode' $auth))
    $third.externalReferences=@(@{type='website';url='https://learn.microsoft.com/microsoft-edge/webview2/'})
    $components.Add($ref,$third)
    $shipping.Add($ref)
    $artifacts.Add([ordered]@{path=$webview;sha256=$sha;authenticode=$auth;fileVersion=$version;crate=$null})
} elseif (!$Candidate) {
    throw "Release artifact missing: $webview"
}

$npm=Read-Json (Join-Path $inputs 'npm-sbom.json')
$studioScope=$null
$npmCount=0
foreach($set in $npm.packageSets) {
    $local=$set.packageSet -in @('Studio UI','Browser Pack')
    if (!$local) { continue }
    $slug=if($set.packageSet -eq 'Studio UI') {'studio-ui'} else {'browser-pack'}
    $lock=if($slug -eq 'studio-ui') {'offline/ui/package-lock.json'} else {'pilot/browser/package-lock.json'}
    Test-SourceInput $lock $set.packageLockSha256
    $groupRef="agentos:npm:$slug"
    $group=New-Component $groupRef 'application' $set.packageSet $set.version
    $group.properties=@(
        (New-Property 'npm:lock-sha256' $set.packageLockSha256),
        (New-Property 'scope' $set.appliesTo)
    )
    $components.Add($groupRef,$group)
    $refs=@{}
    foreach($package in $set.resolvedDependencies) {
        if (!$package.version) { throw "Unresolved lock package: $($package.path)" }
        $purl=Get-PackageUrl 'npm' $package.name $package.version
        $ref="agentos:npm:$slug/$($package.path)"
        $dep=New-Component $ref 'library' $package.name $package.version
        $dep.purl=$purl
        $dep.properties=@(
            (New-Property 'npm:lock-path' $package.path),
            (New-Property 'npm:optional' $package.optional.ToString().ToLowerInvariant()),
            (New-Property 'npm:development' $package.dev.ToString().ToLowerInvariant())
        )
        if ($h=New-IntegrityHash $package.integrity) { $dep.hashes=@($h) }
        if ($url=Get-SafeUrl $package.source) { $dep.externalReferences=@(@{type='distribution';url=$url}) }
        Set-DeclaredLicense $dep $package.license $null
        $components.Add($ref,$dep)
        $refs[$package.path]=$ref
        $npmCount++
    }
    $direct=@($set.directDependencies | ForEach-Object { $refs[$_.path] })
    Add-Dependency $groupRef $direct
    if ($slug -eq 'studio-ui') { $studioScope=$groupRef }
}
if (!$studioScope) { throw 'Studio UI scope missing from npm lock inventory.' }
$studioRef='agentos:file:AgentOS-Studio.exe'
if ($dependencies.ContainsKey($studioRef)) {
    $dependencies[$studioRef].dependsOn+=@($studioScope)
}

$images=Read-Json (Join-Path $inputs 'mall-oci-provenance.json')
$labRef='agentos:lab:mall-025'
$labComponent=New-Component $labRef 'application' 'Isolated Mall lab' $ReleaseVersion
$labComponent.scope='optional'
$labComponent.properties=@(New-Property 'scope' 'separate experimental runtime; container archives not in the Windows release')
$components.Add($labRef,$labComponent)
$imageRefs=[Collections.Generic.List[string]]::new()
foreach($image in $images.images) {
    if (!$image.archiveHashRecomputed -or !$image.configHashRecomputed -or
        $image.sourceManifestDigest -cnotmatch '^sha256:[a-f0-9]{64}$' -or
        $image.imageConfigDigest -cnotmatch '^sha256:[a-f0-9]{64}$') {
        throw "Unverified isolated OCI image $($image.name)"
    }
    $ref="agentos:oci:$($image.name)@$($image.sourceManifestDigest)"
    $item=New-Component $ref 'container' $image.name $image.tag
    $item.hashes=@(New-Hash $image.archiveSha256)
    $item.properties=@(
        (New-Property 'oci:source' $image.source),
        (New-Property 'oci:registry-manifest-digest' $image.sourceManifestDigest),
        (New-Property 'oci:config-digest' $image.imageConfigDigest),
        (New-Property 'hash:subject' 'verified locally cached Docker TAR archive'),
        (New-Property 'oci:license-scope' 'upstream named component only; image layers not audited')
    )
    Set-DeclaredLicense $item $image.upstreamComponentLicense $image.upstreamLicenseSource
    $components.Add($ref,$item)
    $imageRefs.Add($ref)
}
if ($imageRefs.Count -ne 6) { throw 'Expected six verified Mall image receipts.' }
Add-Dependency $labRef $imageRefs.ToArray()
Add-Dependency $rootRef $shipping.ToArray()
foreach($edge in $dependencies.Values) {
    foreach($target in $edge.dependsOn) {
        if (!$target -or !$components.ContainsKey($target)) { throw "Broken dependency reference in $($edge.ref)" }
    }
}
Write-Json 'AgentOS-0.2.5.cdx.json' ([ordered]@{
    '$schema'='https://cyclonedx.org/schema/bom-1.6.schema.json'
    bomFormat='CycloneDX'; specVersion='1.6'; serialNumber='urn:uuid:'+[Guid]::NewGuid().ToString()
    version=1
    metadata=$metadata
    components=@($components.Values | Sort-Object {$_['bom-ref']})
    dependencies=@($dependencies.Values | Sort-Object ref)
    compositions=@(@{aggregate='incomplete';assemblies=@($rootRef,$labRef)})
})

$experiment=Read-Json (Join-Path $adv 'advanced-validation.json')
$gum=Read-Json (Join-Path $adv 'frida-gum-source.json')
$ce=Read-Json (Join-Path $adv 'ce-official-release-observation.json')
$community=Read-Json (Join-Path $adv 'wleeaf-release-provenance.json')
$licenseSources=Read-Json (Join-Path $adv 'license-source-hashes.json')
$gumLicense=$licenseSources | Where-Object key -ceq 'frida-gum-license'
$communityLicense=$licenseSources | Where-Object key -ceq 'wleeaf-project-license'
Write-Json 'experiment-only-components.json' ([ordered]@{
    includedInWindowsDistribution=$false
    reason='Research inputs used only for owned-fixture tests or documentary license review.'
    fridaGum=[ordered]@{
        version=$gum.version; sha256=$gum.digest; source=$gum.source
        pinnedSource='https://github.com/frida/frida-gum/tree/5ee7ae3f1719db72b0b621f660d3a2fff4d045a4'
        license='wxWindows Library Licence 3.1'; licenseSource=$gumLicense.source; licenseSha256=$gumLicense.sha256
        linkedHarnessShipped=$false; ownFixtureTestPassed=$experiment.fridaGum.pass
    }
    officialCe=$ce
    communityCe=[ordered]@{
        version=$community.tag; commit=$community.commit; release=$community.browserUrl
        assets=$community.archives; projectLicense='MIT'; licenseSource=$communityLicense.source
        licenseSha256=$communityLicense.sha256; binaryLicenseGate='LICENSE_REVIEW_REQUIRED'
        exactDebInspected=$experiment.ce.communityDebVerified
        cliIdentity='cescan executable in same v1.3.1 archive; links the community cecore library'
        automaticallyInstalled=$false
    }
})
Write-Json 'release-artifact-provenance.json' ([ordered]@{
    version=$ReleaseVersion; gitCommit=$commit; gitTree=$tree; candidate=$Candidate.IsPresent
    requiredFiles=$expected.ToArray(); includedFiles=$artifacts.ToArray()
    cargoTarget=$rust.target; rustCrateGroupCount=$rust.crates.Count; rustDependencyCount=$knownRust.Count
    npmComponentCount=$npmCount; verifiedOciArchiveCount=$imageRefs.Count
    coverage='Lockfile provenance, compiled artifact hashes, isolated OCI evidence. Does not infer full binary or layer-level composition.'
})
foreach($file in @('rust-sbom.json','npm-sbom.json','toolchain-provenance.json','mall-oci-provenance.json','mall-source-provenance.json')){
    Copy-Item -LiteralPath (Join-Path $inputs $file) -Destination $out
}
Remove-Item -LiteralPath $incomplete
Write-Output "Generated CycloneDX 1.6 for $($artifacts.Count) release binaries, $npmCount npm entries and $($imageRefs.Count) OCI images."
