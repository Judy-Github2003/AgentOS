#requires -Version 7.2
param(
    [Parameter(Mandatory)] [string] $Operation,
    [string] $Work = "$env:LOCALAPPDATA\AgentOS-Discovery-Lab\integration-028\platform",
    [switch] $CollectorOnly
)
$ErrorActionPreference='Stop'
if ($Operation -cnotmatch '^[0-9a-f]{32}$') { throw 'Bad synthetic operation ID' }
$rows = (Get-Content -Raw "$Work\desktop-$Operation\decisions.json" | ConvertFrom-Json).recording.events
if ($rows.Count -ne 2 -or $rows.type -join ',' -ne 'agentos.synthetic.Decision,agentos.synthetic.Decision' -or
    $rows.values.operation -join ',' -ne "$Operation,$Operation" -or $rows.values.request -join ',' -ne 'request-0,request-1' -or
    $rows.values.result -join ',' -ne 'accepted,duplicate') { throw 'Only the two fixture decisions can be sent' }
$workDir = Join-Path $Work ("traces-$Operation-" + [guid]::NewGuid().ToString('N').Substring(0,8))
$null = New-Item -ItemType Directory -Path $workDir
$ports = @()
$listeners = @()
try {
    foreach($index in 0..4) {
        $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
        $listener.Start()
        $listeners += $listener
        $ports += $listener.LocalEndpoint.Port
    }
} finally { foreach($listener in $listeners){ $listener.Stop() } }
$ingest,$health,$store,$query,$grpc = $ports
$exporters = if ($CollectorOnly) { 'file' } else { 'file, otlp_http' }
$sink = if ($CollectorOnly) { '' } else { @"
  otlp_http:
    endpoint: http://127.0.0.1:$store
    retry_on_failure:
      enabled: false
    sending_queue:
      enabled: false
"@ }
@"
extensions:
  health_check:
    endpoint: 127.0.0.1:$health
receivers:
  otlp:
    protocols:
      http:
        endpoint: 127.0.0.1:$ingest
exporters:
  file:
    path: ./spans.jsonl
    flush_interval: 100ms
$sink
service:
  extensions: [health_check]
  telemetry:
    metrics:
      level: none
  pipelines:
    traces:
      receivers: [otlp]
      exporters: [$exporters]
"@ | Set-Content "$workDir\otelcol.yaml"
@"
extensions:
  jaeger_storage:
    backends:
      local:
        memory:
          max_traces: 8
  jaeger_query:
    storage:
      traces: local
    http:
      endpoint: 127.0.0.1:$query
    grpc:
      endpoint: 127.0.0.1:$grpc
receivers:
  otlp:
    protocols:
      http:
        endpoint: 127.0.0.1:$store
exporters:
  jaeger_storage_exporter:
    trace_storage: local
service:
  extensions: [jaeger_storage, jaeger_query]
  telemetry:
    metrics:
      level: none
  pipelines:
    traces:
      receivers: [otlp]
      exporters: [jaeger_storage_exporter]
"@ | Set-Content "$workDir\jaeger.yaml"

$children = [Collections.Generic.List[Diagnostics.Process]]::new()
function Start-LocalObserver([string]$name,[int[]]$expected,[string]$phase) {
    $exe = Join-Path $Work "$name.exe"
    $p = Start-Process -FilePath $exe -ArgumentList @('--config',"$name.yaml") -WorkingDirectory $workDir -WindowStyle Hidden -PassThru -RedirectStandardError "$workDir\$phase.err" -RedirectStandardOutput "$workDir\$phase.out"
    $children.Add($p)
    for($i=0;$i -lt 18;$i++) {
        Start-Sleep -Milliseconds 150
        if ($p.HasExited) { Get-Content "$workDir\$phase.err" | Write-Warning; throw "$name start failed" }
        $owned = @(Get-NetTCPConnection -OwningProcess $p.Id -State Listen -ErrorAction SilentlyContinue)
        if (@($owned | Where-Object { $_.LocalAddress -ne '127.0.0.1' -or $_.LocalPort -notin $expected }).Count) { throw 'Unexpected listener' }
        if ($owned.Count -eq $expected.Count) {
            $owned | Select-Object LocalAddress,LocalPort,OwningProcess | ConvertTo-Json | Set-Content "$workDir\$phase.listeners.json"
            return $p
        }
    }
    throw "$name did not bind the expected loopback ports"
}

$handler = [Net.Http.HttpClientHandler]::new()
$handler.UseProxy = $false
$handler.AllowAutoRedirect = $false
$client = [Net.Http.HttpClient]::new($handler)
$client.Timeout = [TimeSpan]::FromSeconds(4)
function Read-LocalStatus([string]$url) {
    try {
        $response = $client.GetAsync($url).GetAwaiter().GetResult()
        try { return [int]$response.StatusCode } finally { $response.Dispose() }
    } catch { return 'unreachable' }
}
function Read-LocalBody([string]$url) {
    return $client.GetStringAsync($url).GetAwaiter().GetResult()
}

$collector = "$Work\otelcol.exe"
$jaeger = "$Work\jaeger.exe"
$healthUri = "http://127.0.0.1:$health/"
$queryUri = "http://127.0.0.1:$query/api/traces"
$report = [ordered]@{operation=$Operation; origin='JFR decisions converted to OTLP JSON by lab script'; collector=(& $collector --version); mode=if ($CollectorOnly) {'collector-only'} else {'collector-jaeger'}}
try {
    if (!$CollectorOnly) {
        $report.jaeger = (& $jaeger --version)
        $backend = Start-LocalObserver jaeger @($store,$query,$grpc) 'jaeger'
        $report.services = Read-LocalStatus "http://127.0.0.1:$query/api/services"
        if ($report.services -ne 200) { throw 'Jaeger query not ready' }
    }
    $first = Start-LocalObserver otelcol @($ingest,$health) 'first'
    $report.healthy = Read-LocalStatus $healthUri
    $first.Kill()
    $first.WaitForExit()
    $report.stopped = Read-LocalStatus $healthUri
    $second = Start-LocalObserver otelcol @($ingest,$health) 'second'
    $report.recovered = Read-LocalStatus $healthUri
    if ($report.healthy -ne 200 -or $report.stopped -ne 'unreachable' -or $report.recovered -ne 200) { throw 'Collector lifecycle failed' }

    $spans = foreach($row in $rows) {
        $at = (([DateTimeOffset]$row.values.startTime).UtcTicks - [DateTimeOffset]::UnixEpoch.UtcTicks) * 100L
        [ordered]@{
            traceId=$Operation; spanId=[guid]::NewGuid().ToString('N').Substring(0,16)
            # JFR decisions are instantaneous. Use one positive transport tick to avoid a Jaeger zero-duration repair.
            name=$row.type; kind=1; startTimeUnixNano="$at"; endTimeUnixNano="$($at+1000L)"
            attributes=@(
                @{key='lab.request'; value=@{stringValue=$row.values.request}},
                @{key='lab.result'; value=@{stringValue=$row.values.result}}
            )
        }
    }
    $body = @{resourceSpans=@(@{
        resource=@{attributes=@(@{key='service.name';value=@{stringValue='agentos-synthetic'}})}
        scopeSpans=@(@{scope=@{name='agentos.lab.jfr'}; spans=$spans})
    })} | ConvertTo-Json -Depth 15
    $body | Set-Content "$workDir\otlp.json"
    $payload = [Net.Http.StringContent]::new($body,[Text.Encoding]::UTF8,'application/json')
    $post = $client.PostAsync("http://127.0.0.1:$ingest/v1/traces",$payload).GetAwaiter().GetResult()
    try {
        $report.post = [int]$post.StatusCode
        $post.Content.ReadAsStringAsync().GetAwaiter().GetResult() | Set-Content "$workDir\response.json"
    } finally { $post.Dispose(); $payload.Dispose() }
    $partial = (Get-Content -Raw "$workDir\response.json" | ConvertFrom-Json).partialSuccess
    if ($report.post -ne 200 -or [int]$partial.rejectedSpans -gt 0 -or $partial.errorMessage) { throw 'OTLP rejected or partial. Do not retry.' }
    for($i=0;$i -lt 25;$i++) {
        Start-Sleep -Milliseconds 120
        if ((Get-Item "$workDir\spans.jsonl").Length -gt 0) { break }
    }
    $exported = (Get-Content "$workDir\spans.jsonl" -Raw | ConvertFrom-Json).resourceSpans.scopeSpans.spans
    if ($exported.Count -ne 2 -or $exported.traceId -join ',' -ne "$Operation,$Operation" -or
        $exported.spanId -join ',' -ne ($spans.spanId -join ',')) { throw 'Collector receipt mismatch' }
    $report.fileSpans = $exported.Count
    if (!$CollectorOnly) {
        $missingTrace = [guid]::NewGuid().ToString('N')
        $report.unrelated = Read-LocalStatus "$queryUri/$missingTrace"
        if ($report.unrelated -ne 404) { throw 'Unrelated trace must not match' }
        $data = Read-LocalBody "$queryUri/$Operation"
        $data | Set-Content "$workDir\jaeger.json"
        $saved = ($data | ConvertFrom-Json).data.spans
        if ($saved.Count -ne 2 -or @($saved | Where-Object { $_.warnings }).Count) { throw 'Jaeger count mismatch or normalization warning' }
        foreach($span in $spans) {
            $match = @($saved | Where-Object { $_.spanID -eq $span.spanId -and $_.traceID -eq $Operation -and $_.operationName -eq $span.name })
            if ($match.Count -ne 1) { throw 'Jaeger identity mismatch' }
            foreach($a in $span.attributes) {
                if (@($match.tags | Where-Object { $_.key -eq $a.key -and $_.value -eq $a.value.stringValue }).Count -ne 1) { throw 'Jaeger request/result mismatch' }
            }
        }
        $report.queried = $saved.Count
    }
} finally {
    $client.Dispose()
    foreach($p in $children) {
        if (!$p.HasExited) { $p.Kill(); $p.WaitForExit() }
        $p.Dispose()
    }
    $report | ConvertTo-Json -Depth 6 | Set-Content "$workDir\traces.json"
    Get-Content "$workDir\traces.json"
}
