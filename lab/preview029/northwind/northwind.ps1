#requires -Version 7.2
[CmdletBinding()]param([switch]$Live)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$base='https://services.odata.org/V4/Northwind/Northwind.svc/'
$dir=$PSScriptRoot
if ($Live) {
    $dir=Join-Path $PSScriptRoot ("live-"+[DateTime]::UtcNow.ToString('yyyyMMddTHHmmssfffffffZ'))
    New-Item -ItemType Directory -Path $dir | Out-Null
}
$entries=[Collections.Generic.List[object]]::new()
$pages=[ordered]@{}
function Assert-Check ($condition,$reason) {if (!$condition) {throw $reason}}
function Read-Response ([string]$suffix,[string]$name) {
    $url=$base+$suffix
    $file=Join-Path $dir $name
    if ($Live) {
        $r=Invoke-WebRequest -Method Get -Uri $url -SslProtocol Tls12 -MaximumRedirection 0 -TimeoutSec 30
        Assert-Check ($r.StatusCode -eq 200) "Unexpected HTTP status for $name"
        [IO.File]::WriteAllBytes($file,$r.RawContentStream.ToArray())
    }
    $hash=(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
    $entries.Add([ordered]@{file=$name; url=$url; sha256=$hash; savedUtc=(Get-Item -LiteralPath $file).LastWriteTimeUtc.ToString('o')})
    return [IO.File]::ReadAllText($file)
}
function Read-Collection ($name,$entity,$query,$id) {
    $p=$entity+'?'+$query
    $seen=@{}
    $rows=[Collections.Generic.List[object]]::new()
    $sizes=[Collections.Generic.List[int]]::new()
    $total=$null
    while ($p) {
        Assert-Check ($p -cmatch ('^'+$entity+'\?[a-zA-Z0-9_,$%=&]+$') -and !$seen.ContainsKey($p) -and $sizes.Count -lt 30) 'Unexpected or circular continuation'
        $seen[$p]=$true
        $doc=Read-Response $p "$name-$($seen.Count).json" | ConvertFrom-Json -AsHashtable
        Assert-Check ($doc['@odata.context'].StartsWith($base+'$metadata#'+$entity+'(')) 'Wrong collection'
        if ($null -eq $total) {$total=$doc['@odata.count']}
        Assert-Check ($null -ne $total -and $total -eq $doc['@odata.count']) 'Count absent or changed'
        $sizes.Add($doc.value.Count)
        foreach ($row in $doc.value) { $rows.Add($row) }
        $p=$doc['@odata.nextLink']
        if ($p -and $p.StartsWith($base)) {$p=$p.Substring($base.Length)}
    }
    Assert-Check ($rows.Count -eq $total -and @($rows | ForEach-Object {$_[$id]} | Sort-Object -Unique).Count -eq $total) "Incomplete or duplicate $entity"
    $pages[$name]=[ordered]@{count=$total;pageSizes=$sizes;lastPageHasNext=$false}
    return $rows.ToArray()
}
$service=Read-Response '' service.json | ConvertFrom-Json -AsHashtable
Assert-Check ($service['@odata.context'] -ceq ($base+'$metadata')) 'Metadata reference changed'
[xml]$metadata=Read-Response '$metadata' metadata.xml
$schema=$metadata.Edmx.DataServices.Schema
$productFields='ProductID,ProductName,CategoryID,UnitsInStock,ReorderLevel,Discontinued'
$categoryFields='CategoryID,CategoryName'
foreach ($def in @(@('Products','Product',$productFields),@('Categories','Category',$categoryFields))) {
    $entity,$type,$select=$def
    $route=$service.value | Where-Object { $_.name -ceq $entity }
    Assert-Check ($route.kind -ceq 'EntitySet' -and $route.url -ceq $entity) "Missing $entity"
    $set=($schema | Where-Object Namespace -CEQ 'ODataWebV4.Northwind.Model').EntityContainer.EntitySet | Where-Object Name -CEQ $entity
    Assert-Check ($set.EntityType -ceq "NorthwindModel.$type") "Type mismatch $entity"
    $props=(($schema | Where-Object Namespace -CEQ 'NorthwindModel').EntityType | Where-Object Name -CEQ $type).Property
    foreach ($field in $select.Split(',')) {
        $expected=switch -Regex ($field) {'Name$' {'Edm.String'} 'ID$' {'Edm.Int32'} '^Discontinued$' {'Edm.Boolean'} default {'Edm.Int16'}}
        Assert-Check (($props|Where-Object Name -CEQ $field).Type -ceq $expected) "Invalid metadata $field"
    }
}
$projection='$select='+$productFields+'&$count=true&$orderby=ProductID'
$all=@(Read-Collection products Products $projection ProductID)
$cats=@(Read-Collection categories Categories ('$select='+$categoryFields+'&$count=true&$orderby=CategoryID') CategoryID)
$remote=@(Read-Collection filtered Products ('$filter=Discontinued%20eq%20false%20and%20UnitsInStock%20lt%20ReorderLevel&'+$projection) ProductID)
$byId=@{}
foreach ($cat in $cats) {$byId[[string]$cat.CategoryID]=$cat.CategoryName}
foreach ($item in @($all+$remote)) {
    foreach ($key in $productFields.Split(',')) { Assert-Check ($null -ne $item[$key]) "Missing or null $key" }
    Assert-Check ($item.Discontinued -is [bool] -and $byId[[string]$item.CategoryID]) 'Invalid availability or category'
}
$local=@($all | Where-Object { !$_.Discontinued -and $_.UnitsInStock -lt $_.ReorderLevel })
Assert-Check ($local.Count -eq $remote.Count) 'Filter counts differ'
for ($i=0;$i -lt $local.Count;$i++) {
    foreach ($key in $productFields.Split(',')) { Assert-Check ($local[$i][$key] -ceq $remote[$i][$key]) "Filter mismatch at $i $key" }
}
$ranked=@(foreach ($row in $local) {
    [pscustomobject]@{id=$row.ProductID; product=$row.ProductName; categoryId=$row.CategoryID; category=$byId[[string]$row.CategoryID]; stock=$row.UnitsInStock; reorderLevel=$row.ReorderLevel; gap=$row.ReorderLevel-$row.UnitsInStock}
})
$ranked=@($ranked | Sort-Object @{Expression='gap';Descending=$true},id)
$summary=[ordered]@{
    source=$base; verification='Same source, server filter vs local full scan. Six fields checked per match.'
    pages=$pages; matched=$ranked.Count; totalGap=($ranked | Measure-Object gap -Sum).Sum
    top5=@($ranked | Select-Object -First 5); matches=$ranked
}
$manifest=Join-Path $dir 'sources.json'
if (!$Live -and (Test-Path -LiteralPath $manifest)) {
    $original=(Get-Content -LiteralPath $manifest -Raw | ConvertFrom-Json)
    Assert-Check ($original.Count -eq $entries.Count) 'Source list size changed'
    for ($i=0;$i -lt $entries.Count;$i++) {
        foreach ($key in 'file','url','sha256') { Assert-Check ($original[$i].$key -ceq $entries[$i][$key]) "Source mismatch $i $key" }
    }
} else {ConvertTo-Json -InputObject $entries -Depth 6 | Set-Content -LiteralPath $manifest -Encoding utf8}
$resultPath=Join-Path $dir result.json
$json=$summary | ConvertTo-Json -Depth 8
if (!$Live -and (Test-Path -LiteralPath $resultPath)) {
    Assert-Check (([IO.File]::ReadAllText($resultPath).Trim() -replace '\r\n',"`n") -ceq ($json -replace '\r\n',"`n")) 'Derived result changed'
} else { [IO.File]::WriteAllText($resultPath,$json) }
Write-Output $json
