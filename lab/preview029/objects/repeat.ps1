# Requires Windows PowerShell 7, a Rust 2024 toolchain, cached Cargo packages, and Node 24.
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$root = Join-Path $PSScriptRoot ('repeat-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
foreach ($file in 'Cargo.toml','Cargo.lock','fixture.rs','judge.rs','score.mjs','checks.mjs') {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $root
}
Push-Location -LiteralPath $root
try {
    & cargo build --locked --offline --target-dir (Join-Path $root 'target')
    if ($LASTEXITCODE) { throw 'Build failed' }
    foreach ($bin in 'fixture','judge') {
        Copy-Item -LiteralPath (Join-Path $root "target/debug/$bin.exe") -Destination $root
    }
    & ./fixture.exe 1
    if ($LASTEXITCODE) { throw 'Discovery start failed' }
    & ./judge.exe round-1.txt | Set-Content -LiteralPath discovery.json -Encoding utf8
    if ($LASTEXITCODE) { throw 'Discovery failed' }
    & ./fixture.exe 2
    if ($LASTEXITCODE) { throw 'Independent start failed' }
    & ./judge.exe round-1.txt round-2.txt | Set-Content -LiteralPath judgment.json -Encoding utf8
    if ($LASTEXITCODE) { throw 'Analysis failed' }
    & node score.mjs | Set-Content -LiteralPath score.json -Encoding utf8
    if ($LASTEXITCODE) { throw 'Disagreement' }
    & node checks.mjs | Set-Content -LiteralPath replay-checks.json -Encoding utf8
    if ($LASTEXITCODE) { throw 'Negative controls failed' }
    Get-Content -Raw score.json | ConvertFrom-Json | Select-Object scenarios,matched,disagreements,heldOut,ok
    Split-Path -Leaf $root
} finally { Pop-Location }
