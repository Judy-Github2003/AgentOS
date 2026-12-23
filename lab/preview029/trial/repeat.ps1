# New isolated synthetic lab only. Does not select an external server.
$ErrorActionPreference='Stop'
Push-Location -LiteralPath $PSScriptRoot
try{
  Get-Command git.exe,node.exe -ErrorAction Stop|Out-Null
  if(!(Test-Path -LiteralPath 'C:\Program Files\nodejs\node.exe')){throw 'The audited gateway requires Node 24 installed in Program Files.'}
  if(!(Test-Path -LiteralPath runtime)){New-Item -ItemType Directory -Path runtime |Out-Null}
  $hash='d9ed1fc48ec33a8cb97d7fed3882b4e159efc3fcae3a77d0d240e250d5bf6e21'
  if(!(Test-Path -LiteralPath runtime/gitea.exe)){
    $temporary=Join-Path $PSScriptRoot ('runtime/download-'+[guid]::NewGuid().ToString('N')+'.tmp')
    curl.exe --fail --silent --show-error --location --proto '=https' --max-time 300 --output $temporary 'https://dl.gitea.com/gitea/1.27.3/gitea-1.27.3-windows-4.0-amd64.exe'
    if($LASTEXITCODE -or (Get-FileHash -LiteralPath $temporary).Hash -ne $hash){throw 'Download failed verification'}
    Rename-Item -LiteralPath $temporary -NewName gitea.exe
  }
  if((Get-FileHash -LiteralPath runtime/gitea.exe).Hash -ne $hash){throw 'Unexpected Gitea binary'}
  New-Item -ItemType Directory -Path evidence -Force | Out-Null
  $freeze=[ordered]@{
    utc=[DateTime]::UtcNow.ToString("o")
    source=(Get-FileHash -LiteralPath src/discovery.rs).Hash
    wrapper=(Get-FileHash -LiteralPath src/discover.rs).Hash
    discover=(Get-FileHash -LiteralPath bin/agentos-discover.exe).Hash
    gitea=$hash
    intent="create issue"
  }
  $stamp=Join-Path $PSScriptRoot ("evidence/freeze-"+[guid]::NewGuid().ToString("N")+".json")
  $freeze | ConvertTo-Json | Set-Content -Encoding utf8NoBOM -LiteralPath $stamp
  $result=node.exe --no-warnings run.mjs
  if($LASTEXITCODE){throw 'Trial failed. See the most recent evidence directory.'}
  $run=($result | Select-Object -Last 1 | ConvertFrom-Json).run
  if ($run -notmatch '^[0-9a-f]{32}$'){throw 'Missing isolated trial ID'}
  Move-Item -LiteralPath $stamp -Destination "evidence/$run/freeze.json"
  node.exe --no-warnings verify.mjs $run --local-db
  if($LASTEXITCODE){throw 'Independent trial verification failed'}
}finally{Pop-Location}
