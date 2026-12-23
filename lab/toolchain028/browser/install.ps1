# Run from a dedicated PowerShell process. Installs locally in the lab only.
$ErrorActionPreference='Stop'
$stage=Join-Path $env:LOCALAPPDATA 'AgentOS-Discovery-Lab\integration-028\browser'
$env:TEMP=$env:TMP=Join-Path $stage 'tmp'
$env:npm_config_cache=Join-Path $stage 'npm-cache'
$env:npm_config_userconfig=Join-Path $stage '.npmrc'
$env:npm_config_registry='https://registry.npmjs.org/'
New-Item -ItemType Directory -Path $env:TEMP -Force | Out-Null
foreach ($tool in @('fast','inspect')){
  $output=Join-Path $stage $tool
  New-Item -ItemType Directory -Path $output -Force | Out-Null
  if(Test-Path -LiteralPath (Join-Path $output 'node_modules')){continue}
  Copy-Item -LiteralPath "$PSScriptRoot/locks/$tool/package.json","$PSScriptRoot/locks/$tool/package-lock.json" -Destination $output
  Push-Location -LiteralPath $output
  try {
    npm.cmd ci --ignore-scripts --legacy-peer-deps --no-audit --no-fund --no-update-notifier
    if($LASTEXITCODE -ne 0){throw "Cannot install $tool"}
  } finally {Pop-Location}
}
node "$PSScriptRoot/inspector.mjs"
if($LASTEXITCODE -ne 0){throw 'Inspector smoke test failed'}
