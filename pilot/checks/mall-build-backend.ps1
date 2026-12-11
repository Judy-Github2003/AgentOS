[CmdletBinding()]
param(
    [string] $LabRoot = (Join-Path $env:LOCALAPPDATA 'AgentOS-Discovery-Lab\mall-023'),
    [uri] $LoopbackProxy
)

$ErrorActionPreference = 'Stop'
$lab = [IO.Path]::GetFullPath($LabRoot)
$source = Join-Path $lab 'source\mall'
$expected = 'dcaa93b3150352e5044708d7211b5bed0af4509f'
$commit = (& git -C $source rev-parse HEAD).Trim()
if ($LASTEXITCODE -or $commit -cne $expected) {
    throw 'Mall source checkout does not match the fixed backend commit.'
}

$toolHome = Join-Path $env:LOCALAPPDATA 'AgentOS-Discovery-Lab\environment-0.2.3\tools'
$env:JAVA_HOME = Join-Path $toolHome 'java-17.0.21.1+2'
$maven = Join-Path $toolHome 'maven-3.9.16\bin\mvn.cmd'
if (!(Test-Path -LiteralPath (Join-Path $env:JAVA_HOME 'bin\javac.exe')) -or
    !(Test-Path -LiteralPath $maven)) {
    throw 'Install JDK 17 and Maven using Studio Environment Manager first.'
}

$evidence = Join-Path $lab 'evidence'
New-Item -ItemType Directory -Path $evidence -Force | Out-Null
$localRepo = Join-Path $lab 'm2'
$buildArguments = @(
    '-B', '-ntp', "-Dmaven.repo.local=$localRepo",
    '-Ddocker.skip=true', '-DskipTests', '-pl', 'mall-admin,mall-portal', '-am', 'package'
)
if ($LoopbackProxy) {
    if ($LoopbackProxy.Scheme -ne 'http' -or $LoopbackProxy.Host -cne '127.0.0.1' -or
        $LoopbackProxy.UserInfo -or $LoopbackProxy.AbsolutePath -cne '/' -or $LoopbackProxy.Query -or $LoopbackProxy.Fragment) {
        throw 'Use an HTTP proxy on 127.0.0.1 with a local port.'
    }
    $settings = Join-Path $lab '.maven-settings-win.xml'
    @"
<settings xmlns="http://maven.apache.org/SETTINGS/1.2.0">
  <proxies>
    <proxy>
      <id>local-system-proxy</id><active>true</active><protocol>http</protocol>
      <host>127.0.0.1</host><port>$($LoopbackProxy.Port)</port>
      <nonProxyHosts>localhost|127.0.0.1</nonProxyHosts>
    </proxy>
  </proxies>
</settings>
"@ | Set-Content -LiteralPath $settings -Encoding utf8NoBOM
    $env:MAVEN_OPTS = '-Djavax.net.ssl.trustStoreType=Windows-ROOT -Dhttps.protocols=TLSv1.2 -Djava.net.preferIPv4Stack=true'
    $buildArguments = @('-s', $settings, '-Dmaven.resolver.transport=wagon', '-Dmaven.wagon.rto=35000') + $buildArguments
}

$log = Join-Path $evidence 'maven-windows.log'
Push-Location -LiteralPath $source
try {
    & $maven @buildArguments > $log 2>&1
    $result = $LASTEXITCODE
} finally {
    Pop-Location
}
if ($result -ne 0) {
    Get-Content -LiteralPath $log -Tail 32
    throw "Mall backend build failed with Maven exit code $result."
}

$artifacts = foreach ($module in @('mall-admin','mall-portal')) {
    $target = Join-Path $source "$module\target"
    $files = @(Get-ChildItem -LiteralPath $target -Filter "$module-*.jar" -File)
    if ($files.Count -ne 1) {
        throw "Expected exactly one runtime artifact under $target."
    }
    [pscustomobject]@{
        module = $module
        filename = $files[0].Name
        bytes = $files[0].Length
        sha256 = (Get-FileHash -LiteralPath $files[0].FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    }
}
$artifacts | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $evidence 'backend-artifacts.json') -Encoding utf8NoBOM

$integrity = foreach ($file in (Get-ChildItem -LiteralPath $localRepo -Recurse -File | Sort-Object FullName)) {
    if ($file.Extension -notin @('.jar','.pom')) { continue }
    $relative = [IO.Path]::GetRelativePath($localRepo,$file.FullName).Replace('\','/')
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $relative"
}
$integrity | Set-Content -LiteralPath (Join-Path $evidence 'maven-artifact-sha256.txt') -Encoding utf8NoBOM
$artifacts | Format-Table -AutoSize
