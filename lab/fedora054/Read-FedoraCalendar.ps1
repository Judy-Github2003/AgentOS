#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[a-zA-Z_][a-zA-Z0-9_-]*@[a-zA-Z0-9][a-zA-Z0-9.-]*$')][string] $Target,
    [Parameter(Mandatory)][ValidatePattern('^/home/[a-zA-Z0-9_-]+/\.local/share/agentos/test054\.[a-zA-Z0-9]+$')][string] $LabRoot,
    [Parameter(Mandatory)][string] $Receipt,
    [string] $SaveTo
)
$ErrorActionPreference = 'Stop'
$record = Get-Content -LiteralPath $Receipt -Raw | ConvertFrom-Json
$uidValue = [string]$record.ledger.uid
$digest = [string]$record.ledger.sha256
if ($record.status -cne 'PASS' -or $uidValue -cnotmatch '\Avisit-[0-9a-f]{10}\z' -or $digest -cnotmatch '\A[0-9a-f]{64}\z') {
    throw 'The source record must be a passing AgentOS test with UID and SHA-256.'
}
if (($LabRoot + $Target) -match '[\r\n]') { throw 'Unexpected line break.' }
$reply = & "$env:SystemRoot\System32\OpenSSH\ssh.exe" -T -o StrictHostKeyChecking=yes -o NumberOfPasswordPrompts=1 -o ConnectTimeout=6 $Target "cd $LabRoot && python3 readback.py $uidValue $digest"
if ($LASTEXITCODE -ne 0) { throw 'SSH or readback failed.' }
$parsed = $reply | ConvertFrom-Json
if ($parsed.key -cne $uidValue -or $parsed.sha256 -cne $digest -or
    $parsed.title -cne $record.ledger.title -or $parsed.day -cne $record.ledger.day -or
    $parsed.tools.Count -ne 1 -or $parsed.tools[0] -cne 'calendar_read' -or
    $parsed.code -ne 200 -or !$parsed.stopped -or !$parsed.originalUnchanged) {
    throw 'Independent readback did not match.'
}
$result = $parsed | ConvertTo-Json -Depth 4
if ($SaveTo) {
    $writer = [IO.StreamWriter]::new([IO.File]::Open($SaveTo, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write))
    try { $writer.WriteLine($result) } finally { $writer.Dispose() }
}
$result
