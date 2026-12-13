# This file runs exclusively in the disposable child with its own EventPipe settings.
param([string] $Operation)
$ErrorActionPreference = 'Stop'
if ($Operation -cnotmatch '^[a-f0-9]{32}$') { throw 'Bad operation ID' }
Add-Type -TypeDefinition @'
using System.Diagnostics.Tracing;
[EventSource(Name="AgentOS-Synthetic")]
public sealed class ProbeEvent : EventSource {
    [Event(1,Level=EventLevel.Informational)]
    public void Decision(string operation, string request, string result) {
        WriteEvent(1, operation, request, result);
    }
}
'@
$emitter = [ProbeEvent]::new()
try {
    $seen = [Collections.Generic.HashSet[string]]::new()
    foreach ($i in 0,1) {
        $decision = if ($seen.Add($Operation)) { 'accepted' } else { 'duplicate' }
        $emitter.Decision($Operation, "request-$i", $decision)
    }
    if ($seen.Count -ne 1) { throw 'Expected one entry' }
} finally { $emitter.Dispose() }
