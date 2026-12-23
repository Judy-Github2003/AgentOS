#requires -Version 7.2
[CmdletBinding()]
param(
 [Parameter(Mandatory)][string]$OutDir,
 [switch]$Offline
)
$ErrorActionPreference='Stop'
$OutDir=[IO.Path]::GetFullPath($OutDir)
if(Test-Path -LiteralPath $OutDir){throw "Choose a new folder. Nothing was overwritten."}
$root=$PSScriptRoot
$jobs=[ordered]@{
 catalog=@('agentos-4399')
 trial=@('agentos-action-mcp','agentos-discover')
 stock=@('agentos-online-stock')
 clash=@('agentos-clash-read')
 download=@('wg-stream-check')
 structure=@('agentos-ui-structure')
 playwright=@('agentos-playwright-check')
 etw=@('agentos-private-etw-check')
 'ebpf-user'=@('agentos-ebpf-user-check')
 signals=@('agentos-win-signals')
 objects=@('fixture','judge')
}
$build=if($env:CARGO_TARGET_DIR){[IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)}else{Join-Path $root 'target'}
$extra=if($Offline){@('--offline')}else{@()}
$null=New-Item -ItemType Directory -Path $OutDir
foreach($key in $jobs.Keys){
 $manifest=Join-Path $root "$key/Cargo.toml"
 $flags=@('--locked','--release','--manifest-path',$manifest,'--target-dir',$build)+$extra
 $original=$env:CARGO_HOME
 try{
  if($key -eq 'ebpf-user' -and $env:AGENTOS_RBPF_CARGO_HOME){$env:CARGO_HOME=$env:AGENTOS_RBPF_CARGO_HOME}
  cargo test @flags
  if($LASTEXITCODE){throw "Tests failed for $key"}
  cargo build @flags
  if($LASTEXITCODE){throw "Build failed for $key"}
 }finally{$env:CARGO_HOME=$original}
 $dest=Join-Path $OutDir $key
 if($key -eq 'trial'){$dest=Join-Path $dest 'bin'}
 New-Item -ItemType Directory -Path $dest -Force | Out-Null
 foreach($name in $jobs[$key]){
   Copy-Item -LiteralPath (Join-Path $build "release/$name.exe") -Destination $dest
 }
}
$files=@('README.md','smoke.mjs','catalog/query.cjs','catalog/public.cjs','catalog/查询4399.cmd','objects/score.mjs','objects/checks.mjs','trial/audit.mjs','trial/audit.test.mjs','trial/instance.mjs','trial/run.mjs','trial/verify.mjs','trial/challenge.mjs','trial/pairs.mjs','trial/repeat.ps1','trial/src/discover.rs','trial/src/discovery.rs','trial/src/gateway.rs')
foreach($f in $files){
 $path=Join-Path $OutDir $f
 New-Item -ItemType Directory -Force -Path (Split-Path $path) | Out-Null
 Copy-Item -LiteralPath (Join-Path $root $f) -Destination $path
}
New-Item -ItemType Directory -Force -Path "$OutDir/stock/northwind" | Out-Null
Copy-Item -LiteralPath "$root/northwind/northwind.ps1" -Destination "$OutDir/stock/northwind"
$rows=Get-ChildItem -LiteralPath $OutDir -Recurse -File|Sort-Object FullName|ForEach-Object{
 (Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant()+'  '+[IO.Path]::GetRelativePath($OutDir,$_.FullName).Replace('\','/')
}
$rows | Set-Content -LiteralPath "$OutDir/SHA256SUMS.txt" -Encoding utf8NoBOM
node "$OutDir/smoke.mjs"
if($LASTEXITCODE){throw 'Packaged smoke checks failed'}
