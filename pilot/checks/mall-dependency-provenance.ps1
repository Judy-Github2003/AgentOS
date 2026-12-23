[CmdletBinding()]
param(
    [string] $LabRoot = (Join-Path $env:LOCALAPPDATA 'AgentOS-Discovery-Lab\mall-023')
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = [IO.Path]::GetFullPath($LabRoot)
$m2 = Join-Path $root 'm2'
$evidence = Join-Path $root 'evidence'
$sources = Join-Path $root 'source'

function Read-PomLicense([string] $path, [int] $depth = 0) {
    if (!(Test-Path -LiteralPath $path)) { return @() }
    $settings = [Xml.XmlReaderSettings]::new()
    $settings.DtdProcessing = 'Prohibit'
    $reader = [Xml.XmlReader]::Create($path, $settings)
    try {
        $xml = [Xml.XmlDocument]::new()
        $xml.XmlResolver = $null
        $xml.Load($reader)
    } finally { $reader.Dispose() }
    $nodes = $xml.SelectNodes("/*[local-name()='project']/*[local-name()='licenses']/*[local-name()='license']")
    if ($nodes.Count -gt 0) {
        foreach ($node in $nodes) {
            $label = $node.SelectSingleNode("*[local-name()='name']")
            $link = $node.SelectSingleNode("*[local-name()='url']")
            [ordered]@{
                name = $label.InnerText
                url = $link.InnerText
                declaredIn = [IO.Path]::GetRelativePath($m2,$path).Replace('\','/')
            }
        }
        return
    }
    $parent = $xml.SelectSingleNode("/*[local-name()='project']/*[local-name()='parent']")
    if ($parent -and $depth -lt 12) {
        $group = $parent.SelectSingleNode("*[local-name()='groupId']").InnerText
        $artifact = $parent.SelectSingleNode("*[local-name()='artifactId']").InnerText
        $version = $parent.SelectSingleNode("*[local-name()='version']").InnerText
        if ($group -match '^[A-Za-z0-9_-]+(\.[A-Za-z0-9_-]+)*$' -and
            $artifact -match '^[A-Za-z0-9][A-Za-z0-9_.-]+$' -and $version -match '^[A-Za-z0-9][A-Za-z0-9_.-]+$') {
            $relative = $group.Replace('.','/') + "/$artifact/$version/$artifact-$version.pom"
            Read-PomLicense (Join-Path $m2 $relative) ($depth+1)
        }
    }
}

$jarCandidates = @{}
foreach ($file in (Get-ChildItem -LiteralPath $m2 -Recurse -File -Filter '*.jar')) {
    $jarCandidates[$file.Name] = @($jarCandidates[$file.Name] | Where-Object { $_ }) + $file.FullName
}
$mallRuntime = @('mall-common','mall-mbg','mall-security')
$maven = @(foreach ($app in @('mall-admin','mall-portal')) {
    $artifact = Join-Path $sources "mall/$app/target/$app-1.0-SNAPSHOT.jar"
    $zip = [IO.Compression.ZipFile]::OpenRead($artifact)
    try {
        foreach ($entry in ($zip.Entries | Where-Object FullName -like 'BOOT-INF/lib/*.jar')) {
            $stream = $entry.Open()
            try { $sha = (Get-FileHash -InputStream $stream).Hash.ToLowerInvariant() }
            finally { $stream.Dispose() }
            $licenses = @()
            $pomPath = $null
            $from = $null
            $name = [IO.Path]::GetFileName($entry.FullName)
            if (@($mallRuntime | Where-Object { $name -eq "$_-1.0-SNAPSHOT.jar" }).Count) {
                $licenses = @(@{ name='Apache-2.0'; url='https://github.com/macrozheng/mall/blob/dcaa93b3150352e5044708d7211b5bed0af4509f/LICENSE' })
            } elseif ($jarCandidates.ContainsKey($name)) {
                $candidate = $jarCandidates[$name] | Where-Object { (Get-FileHash -LiteralPath $_).Hash -eq $sha } | Select-Object -First 1
                if ($candidate) {
                    $relative = [IO.Path]::GetRelativePath($m2,$candidate).Replace('\','/')
                    $from = 'https://repo.maven.apache.org/maven2/' + $relative
                    $pom = [IO.Path]::ChangeExtension($candidate, '.pom')
                    if (Test-Path -LiteralPath $pom) {
                        $pomPath = [IO.Path]::GetRelativePath($m2,$pom).Replace('\','/')
                        $licenses = @(Read-PomLicense $pom)
                    }
                }
            }
            [ordered]@{
                module=$app; artifact=$name; sha256=$sha; source=$from
                pom=$pomPath; declaredLicenses=$licenses
            }
        }
    } finally { $zip.Dispose() }
})

$nodeDependencies = @(foreach ($app in @('mall-admin-web','mall-app-web')) {
    $folder = Join-Path $sources $app
    $lock = Get-Content -LiteralPath (Join-Path $folder 'package-lock.json') -Raw | ConvertFrom-Json -AsHashtable
    foreach ($location in $lock.packages.Keys) {
        $item = $lock.packages[$location]
        if (!$location -or !$item.integrity) { continue }
        $hash = $null
        if ($item.integrity -match '^sha512-([A-Za-z0-9+/=]+)$') {
            $fileHash = [Convert]::ToHexString([Convert]::FromBase64String($Matches[1])).ToLowerInvariant()
            $cache = Join-Path $root ("npm-cache/_cacache/content-v2/sha512/" +
                $fileHash.Substring(0,2) + '/' + $fileHash.Substring(2,2) + '/' + $fileHash.Substring(4))
            if (Test-Path -LiteralPath $cache) { $hash = (Get-FileHash -LiteralPath $cache).Hash.ToLowerInvariant() }
        }
        $license = $item.license
        if (!$license) {
            $installed = Join-Path $folder "$location/package.json"
            if (Test-Path -LiteralPath $installed) {
                $license = (Get-Content -LiteralPath $installed -Raw | ConvertFrom-Json -AsHashtable).license
            }
        }
        [ordered]@{ frontend=$app; package=$location; version=$item.version; source=$item.resolved
                    integrity=$item.integrity; sha256=$hash; declaredLicense=$license }
    }
})
[ordered]@{ javaRuntime=$maven; nodeLocks=$nodeDependencies } | ConvertTo-Json -Depth 12 |
    Set-Content -LiteralPath (Join-Path $evidence 'dependency-provenance.json') -Encoding utf8NoBOM
[pscustomobject]@{
    MavenRuntimeEntries = $maven.Count
    MavenMissingDirectLicense = @($maven | Where-Object { !$_.declaredLicenses.Count }).Count
    NpmLockedEntries = $nodeDependencies.Count
    NpmDownloadedSha256 = @($nodeDependencies | Where-Object sha256).Count
}
