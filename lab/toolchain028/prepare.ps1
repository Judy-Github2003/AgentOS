# Fresh lab only. No replacement or import of a previous user profile.
# Requires PowerShell 7, Node 24 and the Windows PHP prerequisites.
$ErrorActionPreference='Stop'
$lab=Join-Path $env:LOCALAPPDATA 'AgentOS-Discovery-Lab/integration-028'
if ($env:DATABASE_URL) {throw 'Start a clean process without DATABASE_URL.'}
if (Test-Path "$lab/kanboard-1.2.58") {throw 'Existing Kanboard installation preserved.'}
if (Test-Path "$lab/lab.auth") {throw 'Existing project member preserved.'}
New-Item "$lab/browser" -ItemType Directory -Force | Out-Null
function Get-VerifiedPackage([string]$Name,[string]$Source,[string]$Hash,[string]$To){
    $zip = Join-Path $lab $Name
    if (!(Test-Path $zip)) {Invoke-WebRequest -Uri $Source -OutFile $zip}
    if ((Get-FileHash $zip).Hash -ne $Hash) {throw "Package hash mismatch $Name"}
    [IO.Compression.ZipFile]::ExtractToDirectory($zip,$To)
}
if (!(Test-Path "$lab/php/php.exe")){
    Get-VerifiedPackage 'php.zip' 'https://windows.php.net/downloads/releases/php-8.3.37-nts-Win32-vs16-x64.zip' '38808A798485E1C0938DFCCE7E942131415FC6C7834F83A5A85A4C4EDB5539D6' "$lab/php"
}
Get-VerifiedPackage 'kanboard.zip' 'https://codeload.github.com/kanboard/kanboard/zip/refs/tags/v1.2.58' '67EE2E7C365B0493A48D0C5D1FB00B20277BE3BFFE7C878F2462AF742561669E' $lab
if(!(Test-Path "$lab/php/php.ini")){
@"
extension_dir="$lab/php/ext"
extension=pdo_sqlite
extension=openssl
extension=mbstring
extension=gd
extension=fileinfo
extension=intl
date.timezone=Asia/Shanghai
display_errors=0
log_errors=1
error_log="$lab/php-error.log"
"@ | Set-Content "$lab/php/php.ini" -Encoding utf8NoBOM
}
& "$lab/php/php.exe" -c "$lab/php/php.ini" "$PSScriptRoot/seed.php"
if($LASTEXITCODE -ne 0 -or !(Test-Path "$lab/lab.auth")){ throw 'Synthetic project creation failed.' }
