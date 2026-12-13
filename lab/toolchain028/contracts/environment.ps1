# Dot-source from a child pwsh process. Settings only apply to this process.
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
$D=Join-Path $env:LOCALAPPDATA 'AgentOS-Discovery-Lab\integration-028\contracts'
$S=$PSScriptRoot
$build=Join-Path $env:LOCALAPPDATA 'AgentOS-Studio-Build'
[void](New-Item -ItemType Directory -Force -Path "$D\tmp", "$D\bin")
$env:CARGO_HOME="$D\cargo"
$env:RUSTUP_HOME="$build\rustup"
$env:RUSTUP_TOOLCHAIN='stable-x86_64-pc-windows-gnullvm'
$env:CARGO_TARGET_DIR="$D\target"
$env:CARGO_PROFILE_DEV_DEBUG='0'
$env:CARGO_BUILD_JOBS='4'
$env:PATH="$D\bin;$D\node_modules\.bin;$build\cargo\bin;$build\llvm-mingw-20261202-ucrt-x86_64\bin;$env:PATH"
$env:TEMP=$env:TMP="$D\tmp"
$env:npm_config_cache="$D\npm-cache"
$env:npm_config_userconfig="$D\.npmrc"
$env:npm_config_registry='https://registry.npmjs.org/'
$env:NO_PROXY='127.0.0.1,localhost'
$env:CI='true'
$env:NO_COLOR='1'
Set-Location -LiteralPath $D
