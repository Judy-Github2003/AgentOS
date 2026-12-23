[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Generator,
    [Parameter(Mandatory)][string]$Gateway,
    [Parameter(Mandatory)][string]$FrozenEvidence,
    [Parameter(Mandatory)][string]$QualifiedRuntime,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [Parameter(Mandatory)][string]$PrivateTestKeyDirectory
)
$ErrorActionPreference='Stop'
$out=[IO.Path]::GetFullPath($OutputDirectory)
$priv=[IO.Path]::GetFullPath($PrivateTestKeyDirectory)
if ((Test-Path -LiteralPath $out) -or (Test-Path -LiteralPath $priv) -or
        $priv.StartsWith($out+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)) {
    throw 'Gate verification requires a fresh output dir and a separate private key dir.'
}
[IO.Directory]::CreateDirectory($out) | Out-Null
[IO.Directory]::CreateDirectory($priv) | Out-Null
$seed=Join-Path $priv 'isolated-lab-signing.seed'
$other=Join-Path $priv 'negative-test-signing.seed'
[IO.File]::WriteAllText($seed,[Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(32)))
[IO.File]::WriteAllText($other,[Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(32)))
$public=Join-Path $out 'isolated-lab-public.hex'
$wrong=Join-Path $out 'untrusted-test-public.hex'
$gates=[ordered]@{
    'business-semantics'='APPROVED: The synthetic workflow uses the pinned Mall application endpoints.'
    'data-scope'='APPROVED: Dedicated WSL, local ports, new synthetic orders and separate database volumes.'
    'permissions'='APPROVED: Explicit Gateway Host grants and separate SELECT-only verifier account.'
    'idempotency'='APPROVED: Same original key returned the original order after persisted readback.'
    'destructive-actions'='APPROVED: The signed tools contain no automatic unguarded cancellation or stock release.'
    'independent-verification'='APPROVED: The bound Mall verification contract and independent SELECT receipt passed.'
    'license'='APPROVED: Code reviewed for isolated local testing; third-party images/CE/Gum are not included in the signed ACP runtime.'
    'compatibility'='APPROVED: Pin three repository commits and normalized exact SNAPSHOT identity.'
}
$results=[System.Collections.Generic.List[object]]::new()
function Run([string]$Name,[string]$Exe,[string[]]$Arguments,[switch]$ExpectFailure) {
    $message=@(& $Exe @Arguments 2>&1 | ForEach-Object {"$_"})
    $exitCode=$LASTEXITCODE
    $passed=if ($ExpectFailure) { $exitCode -ne 0 } else { $exitCode -eq 0 }
    $receipt=[ordered]@{test=$Name;exitCode=$exitCode;expectedFailure=[bool]$ExpectFailure;pass=$passed;output=$message}
    $receipt | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $out "$Name.json") -Encoding utf8NoBOM
    $results.Add($receipt)
    if(!$passed){throw "Unexpected acceptance result for $Name."}
    return ($message -join [char]10)
}
$system=Join-Path $PSScriptRoot '../acp-generator/examples/mall-025.system.json'
$intake=Join-Path $out 'intake'
$draft=Join-Path $out 'draft'
$candidate=Join-Path $out 'candidate'
$signed=Join-Path $out 'signed'
$signed2=Join-Path $out 'signed-review-2'
$review=Join-Path $out 'isolated-lab-approval.json'
$review2=Join-Path $out 'isolated-lab-approval-2.json'
$oldProfile=$env:AGENTOS_GATEWAY_PROFILE
$env:AGENTOS_GATEWAY_PROFILE='mall-hardening-025'
try {
    Run 'import-frozen' $Generator @('acp.discovery.import',$system,$FrozenEvidence,$intake) | Out-Null
    Run 'generate-draft' $Generator @('acp.draft.generate',$intake,$draft) | Out-Null
    Run 'reject-skeleton-registration' $Gateway @('mall-acp-activate',$draft) -ExpectFailure | Out-Null
    Run 'reject-unsigned-legacy-registration' $Gateway @('mall-acp-install',(Join-Path $QualifiedRuntime 'manifest.json')) -ExpectFailure | Out-Null
    Run 'public-key' $Generator @('acp.package.key-public',$seed,$public) | Out-Null
    Run 'wrong-public-key' $Generator @('acp.package.key-public',$other,$wrong) | Out-Null
    Run 'trust-isolated-key' $Gateway @('mall-acp-trust',$public,'--approve-isolated-lab') | Out-Null
    Run 'reject-skeleton-with-established-trust' $Gateway @('mall-acp-activate',$draft) -ExpectFailure | Out-Null
    Run 'qualify-existing-runtime' $Generator @('acp.release.prepare',$draft,$QualifiedRuntime,$candidate) | Out-Null
    $approval=[ordered]@{
        reviewer='AgentOS isolated-lab verification runner'
        reviewedAt=(Get-Date).ToUniversalTime().ToString('o')
        draftSha256=(Get-FileHash -LiteralPath (Join-Path $draft 'SHA256SUMS')).Hash.ToLowerInvariant()
        candidateSha256=(Get-FileHash -LiteralPath (Join-Path $candidate 'SHA256SUMS')).Hash.ToLowerInvariant()
        approvals=$gates;scope='ISOLATED_LAB'
    }
    $approval | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $review -Encoding utf8NoBOM
    $original=$approval.candidateSha256
    $approval.candidateSha256='0'*64
    $stale=Join-Path $out 'stale-approval.json'
    $approval | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $stale -Encoding utf8NoBOM
    $approval.candidateSha256=$original
    Run 'reject-stale-approval' $Generator @('acp.release.sign',$candidate,$stale,$seed,(Join-Path $out 'rejected-stale')) -ExpectFailure | Out-Null
    Run 'sign-first-review' $Generator @('acp.release.sign',$candidate,$review,$seed,$signed) | Out-Null
    Run 'verify-trusted-signature' $Generator @('acp.release.verify',$signed,$public) | Out-Null
    Run 'reject-untrusted-key' $Generator @('acp.release.verify',$signed,$wrong) -ExpectFailure | Out-Null
    $tampered=Join-Path $out 'tampered-test-copy'
    Copy-Item -LiteralPath $signed -Destination $tampered -Recurse
    [IO.File]::AppendAllText((Join-Path $tampered 'runtime/tools.json'),[char]10)
    Run 'reject-byte-change' $Generator @('acp.release.verify',$tampered,$public) -ExpectFailure | Out-Null
    Run 'reject-tampered-activation' $Gateway @('mall-acp-activate',$tampered) -ExpectFailure | Out-Null
    $first=Run 'activate-first' $Gateway @('mall-acp-activate',$signed) | ConvertFrom-Json
    if($first.state -cne 'ACTIVE' -or $first.qualified.verifiedCapabilities.Count -ne 4) { throw 'First activation did not expose the qualified capability set.' }
    $approval.reviewedAt=(Get-Date).ToUniversalTime().ToString('o')
    $approval.approvals.compatibility+=' Same-version approved revision round-trip.'
    $approval | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $review2 -Encoding utf8NoBOM
    Run 'sign-second-review' $Generator @('acp.release.sign',$candidate,$review2,$seed,$signed2) | Out-Null
    $second=Run 'activate-new-reviewed-revision' $Gateway @('mall-acp-activate',$signed2) | ConvertFrom-Json
    if($second.registry.active -ceq $first.registry.active -or $second.registry.previous -cne $first.registry.active) {
        throw 'The new review did not activate as a distinct immutable package.'
    }
    $rollback=Run 'rollback-to-prior-package' $Gateway @('mall-acp-rollback') | ConvertFrom-Json
    if($rollback.registry.active -cne $first.registry.active) { throw 'Rollback did not restore the prior signed package.' }
    $disabled=Run 'disable-package' $Gateway @('mall-acp-disable') | ConvertFrom-Json
    if($disabled.state -cne 'DISABLED' -or $disabled.registry.active) { throw 'Registry stayed active after disable.' }
    $again=Run 'restore-approved-package' $Gateway @('mall-acp-rollback') | ConvertFrom-Json
    if($again.registry.active -cne $first.registry.active) { throw 'Failed restore after disable.' }
    [ordered]@{pass=$true;checks=$results.Count;first=$first;second=$second;disabled=$disabled;restored=$again} |
        ConvertTo-Json -Depth 10 | Set-Content -LiteralPath (Join-Path $out 'activation-gate.json') -Encoding utf8NoBOM
} finally { $env:AGENTOS_GATEWAY_PROFILE=$oldProfile }
