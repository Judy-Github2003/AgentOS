#requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $Studio,
    [Parameter(Mandatory)][string] $Work,
    [Parameter(Mandatory)][string] $Evidence,
    [string] $SevenZip = "$env:ProgramFiles\7-Zip\7z.exe"
)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
if (!$IsWindows) { throw 'Requires a Windows desktop session.' }
$studioPath=(Resolve-Path -LiteralPath $Studio).Path
$seven=(Resolve-Path -LiteralPath $SevenZip).Path
$node=(Get-Command node.exe -CommandType Application | Select-Object -First 1).Source
$setup=(Resolve-Path -LiteralPath "$PSScriptRoot\..\desktop034\tests\Isolated.cs").Path
$compiler=(Resolve-Path -LiteralPath "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe").Path
if (!(Test-Path -LiteralPath (Join-Path (Split-Path -Parent $seven) '7z.sfx'))) {
    throw 'Requires the locally installed 7-Zip Windows GUI SFX module.'
}
foreach ($path in @($Work,$Evidence)) {
    if (![IO.Path]::IsPathFullyQualified($path)) { throw 'Use absolute scratch and evidence paths.' }
    if (Test-Path -LiteralPath $path) { throw "Use a fresh path: $path" }
}
$lab=(New-Item -ItemType Directory -Path $Work).FullName
$proof=(New-Item -ItemType Directory -Path $Evidence).FullName
$target=Join-Path $lab 'rust'
& $compiler /nologo /target:exe "/out:$lab\Isolated.exe" $setup
& cargo build --release --locked --manifest-path "$PSScriptRoot\Cargo.toml" --target-dir $target
$etw=(Resolve-Path -LiteralPath "$target\release\agentos-native-etw.exe").Path
& "$lab\Isolated.exe" $node "$PSScriptRoot\scenario.cjs" $studioPath $etw $seven $lab $proof
& $node "$PSScriptRoot\audit.cjs" $proof | Tee-Object -FilePath "$proof\audit.json"
