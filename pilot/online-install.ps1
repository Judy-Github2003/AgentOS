param(
    [Parameter(Mandatory=$true)][string]$BaselineBundle,
    [string]$QualifiedLabCheckout,
    [switch]$EnableLabAcps
)
$ErrorActionPreference='Stop'
$root=$PSScriptRoot
$cli=Join-Path $root 'windows/agentos.exe'
$distro='AgentOS-Debian-Pilot'
if($EnableLabAcps -and !$QualifiedLabCheckout){
    throw "EnableLabAcps requires the source checkout that passed pilot/lab/qualify.sh."
}

function Run-Runtime {
    & $cli runtime @args
    if($LASTEXITCODE -ne 0){throw "AgentOS runtime operation failed"}
}

$state=Run-Runtime status | ConvertFrom-Json
if(!$state.registered){
    Write-Host "Importing signed Debian 13.8 baseline from $BaselineBundle into $distro"
    Run-Runtime install $BaselineBundle
}
$version=(Run-Runtime health | ConvertFrom-Json).result.version
if($version -eq '0.1.0'){
    Run-Runtime update (Join-Path $root 'runtime-0.2.0')
} elseif($version -ne '0.2.0'){
    throw "Unexpected existing Pilot Runtime version"
}
foreach($site in @('odoo-purchase','dolibarr-purchase')){
    Run-Runtime acp-install (Join-Path $root "acp/$site")
}
if($QualifiedLabCheckout){
    $source=(Resolve-Path -LiteralPath $QualifiedLabCheckout).Path
    if(!(Test-Path -LiteralPath (Join-Path $source 'pilot/lab/p1-peer.sh'))){throw "The pilot source checkout is required."}
    $fedoraPath=(& wsl.exe -d FedoraLinux-45 -u agentos -- /usr/bin/wslpath -a -u ($source.Replace('\','/')) | Out-String).Trim()
    if($LASTEXITCODE -ne 0 -or !$fedoraPath.StartsWith('/mnt/')){throw "Cannot resolve the qualified Fedora lab checkout."}
    $path=Join-Path $env:TEMP ("agentos-lab-connector-"+[guid]::NewGuid().ToString('N'))
    $escaped=$fedoraPath.Replace("'","'\''")
    $line='exec /mnt/c/Windows/System32/wsl.exe -d FedoraLinux-45 -u agentos -- /bin/bash '''+$escaped+'/pilot/lab/p1-peer.sh'' "$@"'
    [IO.File]::WriteAllText($path,("#!/bin/sh"+[char]10+$line+[char]10),[Text.UTF8Encoding]::new($false))
    try {
        $linuxTemp=(& wsl.exe -d $distro -u root -- /usr/bin/wslpath -a -u ($path.Replace('\','/')) | Out-String).Trim()
        if($LASTEXITCODE -ne 0 -or !$linuxTemp.StartsWith('/mnt/')){throw "Cannot resolve connector staging path."}
        & wsl.exe -d $distro -u root -- /usr/bin/install -D -m 0755 $linuxTemp /usr/local/libexec/agentos-p1-pilot
        if($LASTEXITCODE -ne 0){throw "Lab connector installation failed."}
        foreach($site in @('odoo-p1','dolibarr-p1')){
            $reply='{"tool":"erp.capabilities"}' | & wsl.exe -d $distro -u agentos -- /usr/local/libexec/agentos-p1-pilot $site reader | ConvertFrom-Json
            if($LASTEXITCODE -ne 0 -or !$reply.ok -or $reply.result.registry.status -ne 'verified'){
                throw "The lab registry for $site must pass qualification before enabling writes."
            }
        }
    } finally { Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue }
}
if($EnableLabAcps){
    Run-Runtime acp-toggle odoo-purchase enable
    Run-Runtime acp-toggle dolibarr-purchase enable
}
Write-Host "Studio executable: $root/windows/AgentOS-Studio.exe"
