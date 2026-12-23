[CmdletBinding()]
param(
    [string] $LabDirectory = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\mall-023",
    [string] $JavaHome = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\environment-0.2.3\tools\java-17.0.21.1+2",
    [string] $Maven = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\environment-0.2.3\tools\maven-3.9.16\bin\mvn.cmd",
    [int] $WindowsProxyPort = 0
)

$ErrorActionPreference = 'Stop'
$lab = [IO.Path]::GetFullPath($LabDirectory)
$source = Join-Path $lab 'source'
$evidence = Join-Path $lab 'evidence'
$repository = Join-Path $lab 'm2'
New-Item -ItemType Directory -Path $evidence,$repository -Force | Out-Null

$env:JAVA_HOME = $JavaHome
$env:MAVEN_OPTS = '-Xms128m -Xmx768m -Djdk.tls.client.protocols=TLSv1.2 -Dhttps.protocols=TLSv1.2 -Djavax.net.ssl.trustStoreType=Windows-ROOT'
$env:npm_config_cache = Join-Path $lab 'npm-cache'
$env:npm_config_audit = 'false'
$env:npm_config_fund = 'false'
if ($WindowsProxyPort -ge 1024 -and $WindowsProxyPort -le 65535) {
    $env:npm_config_proxy = "http://127.0.0.1:$WindowsProxyPort"
    $env:npm_config_https_proxy = $env:npm_config_proxy
    $proxyXml = "<proxies><proxy><id>local</id><active>true</active><protocol>http</protocol><host>127.0.0.1</host><port>$WindowsProxyPort</port></proxy></proxies>"
} else {
    $proxyXml = ''
}
$settings = Join-Path $lab 'maven-settings.xml'
@"
<settings xmlns="http://maven.apache.org/SETTINGS/1.0.0">
  $proxyXml
  <mirrors><mirror><id>central</id><mirrorOf>*</mirrorOf><url>https://repo1.maven.org/maven2</url></mirror></mirrors>
</settings>
"@ | Set-Content -LiteralPath $settings -Encoding utf8
if (!(Test-Path -LiteralPath (Join-Path $JavaHome 'bin\java.exe')) -or !(Test-Path -LiteralPath $Maven)) {
    throw 'Install Java 17 and Maven using Environment Manager before building Mall.'
}
Write-Output "Node $(& node --version), npm $(& npm.cmd --version)"
$env:VITE_BASE_SERVER_URL = '/api'
$env:VITE_API_BASE_URL = '/api'
$env:VITE_USE_ALIPAY = 'false'
$env:NODE_OPTIONS = '--max-old-space-size=1536'

Push-Location (Join-Path $source 'mall')
try {
    $options = @(
        '-B', '-ntp', '-s', $settings, "-Dmaven.repo.local=$repository",
        '-Dmaven.resolver.transport=wagon', '-Ddocker.skip=true', '-DskipTests'
    )
    & $Maven @options -pl mall-admin,mall-portal -am package 2>&1 |
        Tee-Object -FilePath (Join-Path $evidence 'mall-maven-package.log') | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Maven package failed. See mall-maven-package.log.' }
    & $Maven @options -pl mall-admin,mall-portal help:effective-pom "-Doutput=$(Join-Path $evidence 'effective-pom.xml')" 2>&1 |
        Tee-Object -FilePath (Join-Path $evidence 'mall-maven-effective-pom.log') | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Maven effective POM failed. See mall-maven-effective-pom.log.' }
} finally { Pop-Location }

foreach ($name in 'mall-admin-web','mall-app-web') {
    Push-Location (Join-Path $source $name)
    try {
        & npm.cmd ci 2>&1 | Tee-Object -FilePath (Join-Path $evidence "$name-npm-ci.log") | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "npm ci failed for $name." }
        $target = if ($name -eq 'mall-admin-web') { 'build' } else { 'build:h5' }
        & npm.cmd run $target 2>&1 | Tee-Object -FilePath (Join-Path $evidence "$name-build.log") | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "Frontend build failed for $name." }
    } finally { Pop-Location }
}
