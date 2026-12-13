# Record only the lab versions after running all evidence checks.
$ErrorActionPreference='Stop'
$lab=Join-Path $env:LOCALAPPDATA 'AgentOS-Discovery-Lab/integration-028'
$studio=Join-Path $PSScriptRoot '../../offline/studio/src'
$proof=Get-Content "$PSScriptRoot/crosscheck/report.json" -Raw|ConvertFrom-Json
if($proof.observed.matched_operations -ne 2 -or $proof.signed -or $proof.enabled){throw "Kanboard evidence unconfirmed"}
$records=@{}
foreach($r in (Get-Content "$studio/tools.json" -Raw |ConvertFrom-Json)){
 $path=$r.file.Replace('@system',"$env:SystemRoot/System32").Replace('@pf',$env:ProgramFiles).Replace('@ps',$PSHOME).Replace('@home',$env:USERPROFILE).Replace('@sdk',[Environment]::GetFolderPath('ProgramFilesX86'))
 if(!$path.Contains(':')){$path=Join-Path $lab $path}
 if(Test-Path -LiteralPath $path -PathType Leaf) {
   $item=Get-Item -LiteralPath $path
   $record=@{hash=(Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant();length=$item.Length;version=$r.version}
   if(!$r.version -and $r.id -ne 'hours'){$record.version=($item.VersionInfo.ProductVersion -split ' ')[0]}
   if($r.id -eq 'adapter' -and $record.hash -ne $proof.adapterSha256){throw 'MCP hash differs'}
   if($r.id -eq 'eventpipe'){$record.runtime=$item.FullName}
   $records[$r.id]=$record
 }else{"Missing $($r.id)"}
}
$records|ConvertTo-Json -Depth 4|Set-Content "$studio/tool_receipts.json" -Encoding utf8NoBOM
"Indexed $($records.Count) files"
