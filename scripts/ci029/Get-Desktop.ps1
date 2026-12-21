#Requires -Version 7.4
# Pinned release for the optional local, statistics-only comparison provider.
param([Parameter(Mandatory)][string]$OutDir)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
if (Test-Path -LiteralPath $OutDir) {throw 'Choose a fresh location for the desktop tool.'}
[void](New-Item -ItemType Directory -Path $OutDir)
$bundle=Join-Path $OutDir 'desktop.tar.gz'
$license=Join-Path $OutDir 'LICENSE'
Invoke-WebRequest -Uri 'https://github.com/vercel-labs/agent-desktop/releases/download/v1.4.1/agent-desktop-v1.4.1-x86_64-pc-windows-msvc.tar.gz' -OutFile $bundle
if ((Get-FileHash -LiteralPath $bundle).Hash -ne '6eedf935ad62b73bd8fe2ce029d870694455f9a0b26bc5a548d4e0eebf8a0f7d') {
    throw 'Unexpected Windows agent-desktop archive.'
}
Invoke-WebRequest -Uri 'https://raw.githubusercontent.com/vercel-labs/agent-desktop/v1.4.1/LICENSE' -OutFile $license
if ((Get-FileHash -LiteralPath $license).Hash -ne 'cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30') {
    throw 'Unexpected agent-desktop license.'
}
tar.exe -xzf $bundle -C $OutDir agent-desktop.exe
if ((Get-FileHash -LiteralPath (Join-Path $OutDir 'agent-desktop.exe')).Hash -ne '48a53a92809ea506985ae67d3961327474670964899307e0657ca65ae811192c') {
    throw 'Unexpected agent-desktop binary.'
}