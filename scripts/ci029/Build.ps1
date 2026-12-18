#Requires -Version 7.4
# Run in a fresh Windows x64 checkout. npm ci replaces this checkout's UI dependencies.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BaseArchive,
    [Parameter(Mandatory)][string]$WorkDir
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$BaseArchive = [IO.Path]::GetFullPath($BaseArchive, $PWD.Path)
$WorkDir = [IO.Path]::GetFullPath($WorkDir, $PWD.Path)
$expected = 'b4ee294d6768b613ab69b630ce31ed46431d17339ddc24393d44108b51cae8f3'
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $BaseArchive).Hash -ne $expected) {
    throw 'Invalid 0.2.8 runtime archive SHA-256.'
}
if (Test-Path -LiteralPath $WorkDir) { throw 'Choose a fresh work directory.' }

$oldTarget = $env:CARGO_TARGET_DIR
Push-Location -LiteralPath "$PSScriptRoot/../.."
try {
    $env:CARGO_TARGET_DIR = "$WorkDir/target"
    $version = (Get-Content -LiteralPath offline/studio/tauri.conf.json -Raw | ConvertFrom-Json).version
    $ui = Get-Content -LiteralPath offline/ui/package.json -Raw | ConvertFrom-Json
    if ($ui.version -cne $version) { throw 'UI and Tauri versions disagree.' }
    $manifests = 'offline/studio/Cargo.toml', 'lab/openapi029/Cargo.toml'
    foreach ($manifest in $manifests) {
        $metadata = cargo metadata --locked --format-version 1 --no-deps --manifest-path $manifest | ConvertFrom-Json
        if ($metadata.packages.Count -ne 1 -or $metadata.packages[0].version -cne $version) {
            throw "Version mismatch in $manifest"
        }
    }
    Expand-Archive -LiteralPath $BaseArchive -DestinationPath "$WorkDir/base"
    rustc -vV
    node --version
    Push-Location offline/ui
    try {
        npm.cmd ci --ignore-scripts --no-audit --no-fund
        npm.cmd run build
        npm.cmd install --prefix node_modules/.tc-check --ignore-scripts --no-save --package-lock=false --no-audit --no-fund jsdom@31.3.0
        node tests/tool-center.cjs
        node tests/studio-pages.cjs
    } finally {
        Pop-Location
    }
    foreach ($manifest in $manifests) {
        cargo test --release --locked --manifest-path $manifest
        cargo build --release --locked --manifest-path $manifest
    }
    node --test lab/preview029/trial/audit.test.mjs
    pwsh -NoProfile -File lab/preview029/Build.ps1 -OutDir "$WorkDir/labs"
    $release = "$env:CARGO_TARGET_DIR/release"
    pwsh -NoProfile -File scripts/package-studio029.ps1 -StudioDir $release -BaseDir "$WorkDir/base" -LabsDir "$WorkDir/labs" -OpenApiExe "$release/agentos-openapi-mcp.exe" -OutDir "$WorkDir/out"
    $oldArchive = $env:AGENTOS_TEST_ARCHIVE
    $oldHash = $env:AGENTOS_TEST_SHA256
    try {
        $env:AGENTOS_TEST_ARCHIVE = "$WorkDir/out/AgentOS-MCP-Console-$version.zip"
        $env:AGENTOS_TEST_SHA256 = (Get-Content -LiteralPath "$env:AGENTOS_TEST_ARCHIVE.sha256" -Raw).Substring(0,64)
        cargo test --release --locked --manifest-path offline/studio/Cargo.toml studio_update::tests::packaged_upgrade -- --ignored --exact
    } finally {
        $env:AGENTOS_TEST_ARCHIVE = $oldArchive
        $env:AGENTOS_TEST_SHA256 = $oldHash
    }
} finally {
    $env:CARGO_TARGET_DIR = $oldTarget
    Pop-Location
}
