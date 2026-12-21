#Requires -Version 7.4
# Windows COM control experiment only. No PAD, Office, network, windows or user profiles.
[CmdletBinding()]
param([string]$OutputDirectory = (Join-Path ([IO.Path]::GetTempPath()) 'AgentOS-COM'))
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (!$IsWindows) { throw 'Windows is required.' }
$run = [guid]::NewGuid().ToString('N')
$dir = [IO.Path]::GetFullPath((Join-Path $OutputDirectory $run))
New-Item -Path $dir -ItemType Directory | Out-Null
$ledger = Join-Path $dir 'receipts.xml'
$steps = [Collections.Generic.List[object]]::new()
$counter = [pscustomobject]@{requests=0;commits=0;readBacks=0}

# An in-memory ADODB table owned by this run. Persist only on a real reservation.
function Invoke-StockCommand($request,$operation,$units,$fault) {
    $counter.requests++
    $remaining=12
    $previous=$null
    if ($table.RecordCount -gt 0) {
        $table.MoveFirst()
        while (!$table.EOF) {
            $qty = [int]$table.Fields.Item('Units').Value
            $remaining -= $qty
            if ($table.Fields.Item('OpId').Value -ceq $operation) { $previous=$qty }
            $table.MoveNext()
        }
    }
    if ($units -eq 0) { return "STOCK|$remaining" }
    if ($null -ne $previous) {
        if ($previous -eq $units) { return 'DUPLICATE' }
        return 'CONFLICT'
    }
    if ($units -lt 1 -or $units -gt $remaining) { return 'DENIED' }
    if ($fault -eq 'DROP') { return $null }
    $table.AddNew()
    $table.Fields.Item('OpId').Value=$operation
    $table.Fields.Item('RequestId').Value=$request
    $table.Fields.Item('Sku').Value='KIT42'
    $table.Fields.Item('Units').Value=[int]$units
    $table.Update()
    $temp=Join-Path $dir "$request.xml"
    $table.Save($temp,1) # adPersistXML
    [IO.File]::Move($temp,$ledger,$true)
    $counter.commits++
    if ($fault -ne 'LOST') { return 'ACCEPTED' }
}

# Independent .NET XML reader. No reference to the live COM table.
function Get-Receipts {
    $counter.readBacks++
    if (Test-Path -LiteralPath $ledger) {
        $doc = [Xml.Linq.XDocument]::Load($ledger)
        foreach ($node in $doc.Descendants([Xml.Linq.XName]::Get('row','#RowsetSchema'))) {
            [pscustomobject]@{
                operation=$node.Attribute('OpId').Value
                request=$node.Attribute('RequestId').Value
                sku=$node.Attribute('Sku').Value
                units=[int]$node.Attribute('Units').Value
            }
        }
    }
}

function Test-Reservation($id,$op,$qty,$mode,$expected,$final) {
    $response=Invoke-StockCommand $id $op $qty $mode
    if ($null -eq $response) { $response='UNKNOWN' }
    if ($response -cne $expected) { throw "Unexpected result $id $response" }
    $rows=@(Get-Receipts)
    $receipts=@($rows | Where-Object operation -CEQ $op)
    $remaining=12
    foreach ($row in $rows) { $remaining-=$row.units }
    $outcome='UNKNOWN'
    if ($receipts.Count -eq 1 -and $receipts[0].sku -ceq 'KIT42') {
        $first=$receipts[0]
        if ($first.request -ceq $id -and $first.units -eq $qty) { $outcome='VERIFIED' }
        elseif ($response -ceq 'DUPLICATE' -and $first.units -eq $qty) { $outcome='DUPLICATE' }
        elseif ($response -ceq 'CONFLICT' -and $first.units -ne $qty) { $outcome='CONFLICT' }
    } elseif ($receipts.Count -eq 0) {
        if ($qty -eq 0 -and $response -ceq "STOCK|$remaining") { $outcome='STOCK_MATCH' }
        if ($qty -gt $remaining -and $response -ceq 'DENIED') { $outcome='DENIED' }
    }
    if ($outcome -cne $final) { throw "Independent check failed $id $outcome" }
    $steps.Add([ordered]@{request=$id;operation=$op;units=$qty;fault=$mode;response=$response;receipts=$rows.Count;remaining=$remaining;outcome=$outcome})
}

$table = New-Object -ComObject ADODB.Recordset
try {
    $table.CursorLocation=3 # adUseClient
    foreach ($name in 'OpId','RequestId','Sku') { $table.Fields.Append($name,202,32) }
    $table.Fields.Append('Units',3)
    $table.Open()
    Test-Reservation R1 A1 0 OK 'STOCK|12' STOCK_MATCH
    Test-Reservation R2 A2 3 OK ACCEPTED VERIFIED
    Test-Reservation R3 A2 3 OK DUPLICATE DUPLICATE
    Test-Reservation R4 A2 1 OK CONFLICT CONFLICT
    Test-Reservation R5 A3 10 OK DENIED DENIED
    Test-Reservation R6 A4 2 LOST UNKNOWN VERIFIED
    Test-Reservation R7 A5 2 DROP UNKNOWN UNKNOWN
    Test-Reservation R8 A6 0 OK 'STOCK|7' STOCK_MATCH
} finally {
    if ($table.State -ne 0) { $table.Close() }
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($table)
}
$actual=@(Get-Receipts | ForEach-Object { "$($_.operation),$($_.request),$($_.sku),$($_.units)" })
if (($actual -join '|') -cne 'A2,R2,KIT42,3|A4,R6,KIT42,2' -or $counter.requests -ne 8 -or $counter.commits -ne 2) {
    throw 'Unexpected ledger or additional invocation.'
}
$report=[ordered]@{
    run=$run; utc=[datetime]::UtcNow.ToString('o'); scope='Windows COM / ADODB.Recordset / synthetic inventory'
    padExecuted=$false; synthetic=$true; passed=$true; verifiedWrites=2; unknown=1
    counters=$counter; ledgerSHA256=(Get-FileHash -LiteralPath $ledger).Hash
    uiInteractions=0; screenshots=0; ocr=0; automaticRetries=$counter.requests-$steps.Count
    steps=$steps
}
$report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath "$dir\receipt.json" -Encoding utf8NoBOM
$report | ConvertTo-Json -Depth 6 -Compress
