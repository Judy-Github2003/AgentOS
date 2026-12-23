#requires -Version 7.3
param([switch]$Gateway,[switch]$Compile)
. "$PSScriptRoot\environment.ps1"
$env:RUSTFMT="$D\bin\format-stable.exe"
$env:AGENTOS_STABLE_RUSTFMT=(rustup.exe which rustfmt)
if ($LASTEXITCODE) { throw 'stable rustfmt not found' }
rustc.exe --edition 2024 "$S\format-stable.rs" -o $env:RUSTFMT
if ($LASTEXITCODE) { throw 'format-stable build failed' }
$flags=@()
if ($Gateway) {
    $gatewayExe=Join-Path (Split-Path -Parent $D) 'bin\agentos-kanboard.exe'
    $listener=Get-NetTCPConnection -State Listen -LocalAddress 127.0.0.1 -LocalPort 18286
    if ((Get-Process -Id $listener.OwningProcess).Path -ne $gatewayExe) {
        throw 'Expected the AgentOS Kanboard lab gateway on loopback port 18286'
    }
    $flags+='--gateway'
}
if ($Compile) { $flags+='--compile' }
node.exe "$S\verify.mjs" @flags
exit $LASTEXITCODE
