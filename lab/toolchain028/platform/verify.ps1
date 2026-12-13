#requires -Version 7.2
param([string] $Evidence = "$PSScriptRoot\evidence")
$ErrorActionPreference = 'Stop'
function Read-Receipt([string]$name) {
    return Get-Content -Raw -LiteralPath (Join-Path $Evidence $name) | ConvertFrom-Json
}
$manifest = Read-Receipt 'manifest.json'
if ($manifest.Count -ne 17) { throw "Missing evidence. Found $($manifest.Count) receipts" }
foreach ($entry in $manifest) {
    if ($entry.file -notmatch '^[\w.-]+\.(jsonl?|yaml)$' -or (Get-FileHash -LiteralPath "$Evidence\$($entry.file)").Hash -ne $entry.sha256) { throw "Hash failed $($entry.file)" }
}
$desktop = Read-Receipt 'desktop.json'
$operation = $desktop.operation
if ($operation -cnotmatch '^[0-9a-f]{32}$' -or $desktop.errors.Count -or $desktop.com.result -ne "read-only-$operation" -or
    $desktop.com.unknown -ne '0x80020006' -or $desktop.uia.invocations -ne 1 -or $desktop.uia.after -ne "Previewed-$operation" -or
    $desktop.java.invocations -ne 0 -or !$desktop.java.accessibleAction -or $desktop.java.name -ne "Preview-$operation") { throw 'Desktop receipt mismatch' }
$jfr = (Read-Receipt 'decisions.json').recording.events
$pipe = (Read-Receipt 'eventpipe.json').events
if ($jfr.values.operation -join ',' -ne "$operation,$operation" -or $jfr.values.request -join ',' -ne 'request-0,request-1' -or
    $jfr.values.result -join ',' -ne 'accepted,duplicate' -or $desktop.jfr.commits -ne 1) { throw 'JFR mismatch' }
if ($pipe.operation[0] -eq $operation -or $pipe.operation[0] -ne $pipe.operation[1] -or $pipe.request -join ',' -ne 'request-0,request-1' -or
    $pipe.result -join ',' -ne 'accepted,duplicate') { throw 'EventPipe mismatch' }
$trace = Read-Receipt 'traces.json'
if ($trace.operation -ne $operation -or $trace.healthy -ne 200 -or $trace.stopped -ne 'unreachable' -or
    $trace.recovered -ne 200 -or $trace.unrelated -ne 404 -or $trace.post -ne 200 -or $trace.queried -ne 2) { throw 'Collector lifecycle mismatch' }
foreach ($phase in 'first','second','jaeger') {
    $listeners = Read-Receipt "$phase.listeners.json"
    if (!$listeners.Count -or @($listeners | Where-Object LocalAddress -ne '127.0.0.1').Count) { throw 'Expected local listeners only' }
}
$fileRows = (Read-Receipt 'spans.jsonl').resourceSpans.scopeSpans.spans
$jaeger = (Read-Receipt 'jaeger.json').data.spans
if ($fileRows.Count -ne 2 -or $jaeger.Count -ne 2 -or @($jaeger | Where-Object { $_.warnings }).Count) { throw 'Missing spans or trace normalization warning' }
foreach ($row in $jfr) {
    $request=$row.values.request
    $result=$row.values.result
    $span=@($fileRows | Where-Object { $_.traceId -eq $operation -and $_.name -eq $row.type -and
        ($_.attributes | Where-Object key -eq 'lab.request').value.stringValue -eq $request -and
        ($_.attributes | Where-Object key -eq 'lab.result').value.stringValue -eq $result })
    $saved=@($jaeger | Where-Object { $_.traceID -eq $operation -and $_.spanID -eq $span[0].spanId -and $_.operationName -eq $row.type -and
        ($_.tags | Where-Object key -eq 'lab.request').value -eq $request -and
        ($_.tags | Where-Object key -eq 'lab.result').value -eq $result })
    if ($span.Count -ne 1 -or $saved.Count -ne 1) { throw 'Cross-source identity mismatch' }
}
$cases = Read-Receipt 'duckdb.json'
if ($cases.Count -ne 5 -or @($cases | Where-Object verified).Count -ne 1 -or ($cases | Where-Object verified).scenario -ne 'observed' -or
    ($cases | Where-Object scenario -eq 'observed').duplicate_decisions -ne 1 -or
    ($cases | Where-Object scenario -eq 'repeated').repeated_records -ne 1) { throw 'DuckDB negative controls failed' }
foreach ($name in 'ce-offline','ce-invalid-profile') {
    $ce=Read-Receipt "$name.json"
    $expected = if ($name -eq 'ce-offline') { 'absent' } else { 'unavailable' }
    if ($ce.status.bridge.state -ne $expected -or $ce.status.bridge.verifiedLiveSession -ne $false -or $ce.status.processAccess -ne $false -or
        $ce.tools.Count -ne 8 -or $ce.lifecycle.source -ne 'synthetic:reordered-orders') { throw 'CE sample isolation failed' }
}
Write-Output "Validated $($manifest.Count) hashes, desktop probes, isolated CE samples, EventPipe, two JFR/OTLP/Jaeger pairs and four negative controls."
