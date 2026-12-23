#Requires -Version 7.4
# The test runner uses a separate non-interactive Windows desktop. Never fall back
# to the user's current desktop when the environment cannot create one.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Studio,
    [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$exe=(Resolve-Path -LiteralPath $Studio).Path
$node=(Get-Command node.exe).Source
$folder=[IO.Path]::GetFullPath($Output,$PWD.Path)
if (Test-Path -LiteralPath $folder) {throw 'Select a new folder for this test.'}
[void](New-Item -ItemType Directory -Path $folder)
$compiler="$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
$runner="$folder\Isolated.exe"
$fixture="$folder\Fixture.exe"
& $compiler /nologo "/out:$runner" "$PSScriptRoot\Isolated.cs"
& $compiler /nologo /codepage:65001 /target:winexe "/out:$fixture" /r:System.Windows.Forms.dll /r:System.Drawing.dll "$PSScriptRoot\Fixture.cs"
# Framework csc assigns a new module ID to each build. Bind the follow-up
# Codex test to the binaries just produced in this fresh test directory.
$build = [ordered]@{}
foreach ($file in "$PSScriptRoot\Fixture.cs","$PSScriptRoot\Isolated.cs",$fixture,$runner) {
    $build[[IO.Path]::GetFileName($file)] = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
}
$build | ConvertTo-Json | Set-Content -LiteralPath "$folder\fixture-build.json" -Encoding utf8NoBOM
& $runner $node "$PSScriptRoot\guard.cjs" $folder | Tee-Object -FilePath "$folder\guard.log"
foreach ($name in 'windows','reuse','agent037') {
    & $runner $node "$PSScriptRoot\$name.cjs" $exe $fixture "$folder\$name" | Tee-Object -FilePath "$folder\$name.log"
}
Push-Location "$PSScriptRoot\..\..\..\offline\ui"
try {
    & $runner $node "$PWD\tests\desktop-native.cjs" $exe $fixture "$folder\ui" | Tee-Object -FilePath "$folder\ui.log"
} finally {Pop-Location}
