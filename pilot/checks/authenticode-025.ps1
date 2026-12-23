[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ReleaseDirectory,
    [Parameter(Mandatory)][string]$Report,
    [ValidatePattern('^[A-Fa-f0-9]{40}$')][string]$ApprovedCertificateThumbprint,
    [string]$SignTool,
    [uri]$TimestampServer
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $ReleaseDirectory).Path
$names=@('AgentOS-Studio.exe','agentos.exe','agentosd.exe','agentos-pilotd.exe',
    'agentos-acp-generator.exe','mall/agentos-mall-adapter.exe','AgentOS-Setup.exe')
$existing=@($names | Where-Object { Test-Path -LiteralPath (Join-Path $root $_) -PathType Leaf })
if (!$existing -or (Test-Path -LiteralPath $Report)) { throw 'Choose an existing release and a new report path.' }
if ($ApprovedCertificateThumbprint) {
    if (!$SignTool -or !$TimestampServer -or !$TimestampServer.IsAbsoluteUri -or
            $TimestampServer.Scheme -cne 'https' -or $TimestampServer.UserInfo) {
        throw 'Provide a Windows SDK SignTool path and an approved HTTPS timestamp server.'
    }
    $current = Get-Item -LiteralPath ("Cert:\CurrentUser\My\" + $ApprovedCertificateThumbprint) -ErrorAction Stop
    $identity = $current.EnhancedKeyUsageList | Where-Object { $_.ObjectId -eq '1.3.6.1.5.5.7.3.3' }
    if (!$current.HasPrivateKey -or !$identity -or $current.NotAfter -lt (Get-Date) -or $current.NotBefore -gt (Get-Date)) {
        throw 'The approved certificate is not valid for current code signing.'
    }
    $tool = (Resolve-Path -LiteralPath $SignTool).Path
    $registration = Join-Path $root 'mall/qualified-acp/package.sig'
    if (Test-Path -LiteralPath $registration) {
        throw 'Sign binaries before generating the Ed25519 ACP package. Already-qualified bytes must be rebuilt and reviewed.'
    }
}
$entries=foreach($name in $existing) {
    $file=Join-Path $root $name
    if ($ApprovedCertificateThumbprint) {
        & $tool sign /sha1 $ApprovedCertificateThumbprint /fd SHA256 /tr $TimestampServer.AbsoluteUri /td SHA256 $file | Out-Host
        if ($LASTEXITCODE) { throw "SignTool sign failed for $name." }
        & $tool verify /pa /v $file | Out-Host
        if ($LASTEXITCODE) { throw "SignTool verify failed for $name." }
    }
    $signature=Get-AuthenticodeSignature -LiteralPath $file
    if ($ApprovedCertificateThumbprint -and ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate -or
        $signature.SignerCertificate.Thumbprint -ine $ApprovedCertificateThumbprint)) {
        throw "Authenticode verification did not match the approved signer for $name."
    }
    [ordered]@{
        path=$name; sha256=(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        status=[string]$signature.Status
        signer=$signature.SignerCertificate?.Thumbprint
        timestampSigner=$signature.TimeStamperCertificate?.Thumbprint
    }
}
$reportPath=[IO.Path]::GetFullPath($Report)
[ordered]@{
    requestedSigning=[bool]$ApprovedCertificateThumbprint
    mode=if ($ApprovedCertificateThumbprint) {'SIGNED_AND_VERIFIED'} else {'INVENTORY_ONLY'}
    files=@($entries)
} | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath $reportPath -Encoding utf8NoBOM
