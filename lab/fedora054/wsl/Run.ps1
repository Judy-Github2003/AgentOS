#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$ClangBin,
    [Parameter(Mandatory)][string]$OutDir
)
$ErrorActionPreference = 'Stop'
if (Test-Path -LiteralPath $OutDir) { throw 'Use a fresh output directory.' }
$out = (New-Item -ItemType Directory -Path $OutDir).FullName
$tmp = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ('aos054-' + [guid]::NewGuid().ToString('N')))).FullName
$oldPath = $env:Path
Push-Location -LiteralPath $PSScriptRoot
try {
    $env:Path = "$ClangBin;$oldPath"
    & "$ClangBin\clang.exe" --target=x86_64-linux-gnu -shared -fPIC -fno-omit-frame-pointer -O1 -nostdlib -fuse-ld=lld -o "$tmp\append.so" append.c
    if ($LASTEXITCODE) { throw 'C fixture build failed.' }
    $digest = (Get-FileHash -LiteralPath "$tmp\append.so").Hash
    Copy-Item -LiteralPath "$PSScriptRoot\count.py" -Destination "$tmp\count.py"
    $result = & "$env:SystemRoot\System32\wsl.exe" -d FedoraLinux-45 --user root --cd "$tmp" --exec /usr/bin/python3 -I -S count.py
    if ($LASTEXITCODE) { throw 'WSL self-test failed.' }
    $rec = $result | ConvertFrom-Json
    if ($rec.status -ne 'PASS' -or !$rec.temporaryRootRemoved -or $rec.elfSha256 -ne $digest -or
        $rec.workerUid -ne 1000 -or $rec.counters.enters -ne 7 -or $rec.counters.returns -ne 7 -or
        $rec.fileBytes.primary -ne 56) { throw 'Insufficient proof.' }
    $result | Set-Content -LiteralPath "$out\summary.json" -Encoding utf8NoBOM
    function New-AosFileEvent($Source,$Kind,$Value) {
        [ordered]@{operation=$rec.operation; request=$rec.request; source=$Source; kind=$Kind;
                    entity='synthetic-file-records'; value=[string]$Value} | ConvertTo-Json -Compress
    }
    @(
        New-AosFileEvent app intent 7
        New-AosFileEvent app effect $rec.affectedRecords
        New-AosFileEvent kernel signal ("enter=" + $rec.counters.enters + ",return=" + $rec.counters.returns)
        New-AosFileEvent app readback ($rec.workerBytes / $rec.rowSize)
        New-AosFileEvent ledger verify ($rec.fileBytes.primary / $rec.rowSize)
    ) | Set-Content -LiteralPath "$out\events.jsonl" -Encoding utf8NoBOM
    $result
} finally {
    Pop-Location
    $env:Path = $oldPath
    foreach ($leaf in 'count.py','append.so') {
        $file = Join-Path $tmp $leaf
        if (Test-Path -LiteralPath $file -PathType Leaf) { Remove-Item -LiteralPath $file }
    }
    if (!(Get-ChildItem -LiteralPath $tmp -Force)) { Remove-Item -LiteralPath $tmp }
}
