#requires -Version 7.3
. "$PSScriptRoot\environment.ps1"
$archives=@(
    @{
        Uri='https://github.com/Orange-OpenSource/hurl/releases/download/8.1.0/hurl-8.1.0-x86_64-pc-windows-msvc.zip'
        SHA256='dd4eb70d966f37f872d5df9be3926ea18d97e9a93f216cd0875bf0db447d7798'
        Contents=@('hurl.exe','iconv-2.dll','libcurl.dll','libxml2.dll','nghttp2.dll','z.dll')
    }
    @{
        Uri='https://github.com/oasdiff/oasdiff/releases/download/v1.43.0/oasdiff_1.43.0_windows_amd64.tar.gz'
        SHA256='f838d85b6619f8e2d057381520ae5d68c601300467d957231d91818b9f971360'
        Contents=@('oasdiff.exe')
    }
)
foreach ($entry in $archives) {
    $file = Join-Path $D (Split-Path -Leaf $entry.Uri)
    if (!(Test-Path -LiteralPath $file) -or (Get-FileHash $file).Hash -ne $entry.SHA256) {
        curl.exe -fsSL --proto '=https' --retry 2 --max-time 180 $entry.Uri -o $file
        if ($LASTEXITCODE -or (Get-FileHash $file).Hash -ne $entry.SHA256) { throw "Could not verify $file" }
    }
    $contents=$entry.Contents
    tar.exe -xf $file -C bin @contents
    if ($LASTEXITCODE) { throw "Failed to extract $file" }
}
Copy-Item -LiteralPath "$S\package.json","$S\package-lock.json" -Destination $D
npm.cmd ci --no-fund --no-audit --ignore-scripts
if ($LASTEXITCODE) { throw 'npm ci failed' }
cargo.exe install --locked --root $D --debug cargo-progenitor --version '=0.17.1'
if ($LASTEXITCODE) { throw 'Progenitor installation failed' }
