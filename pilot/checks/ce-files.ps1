#requires -Version 5.1
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Directory)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Read-LabSample([string]$Path, [int]$Limit) {
    $item = Get-Item -LiteralPath $Path -Force
    if ($item -isnot [IO.FileInfo] -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Expected a regular local sample file.'
    }
    $stream = $item.OpenRead()
    try {
        if ($stream.Length -gt $Limit) { throw "Sample exceeds $Limit bytes." }
        $reader = [IO.BinaryReader]::new($stream)
        try { return ,$reader.ReadBytes($Limit + 1) } finally { $reader.Dispose() }
    } finally { $stream.Dispose() }
}

function Assert-LabTable([byte[]]$Bytes, [object[]]$Rounds) {
    $settings = [Xml.XmlReaderSettings]::new()
    $settings.DtdProcessing = [Xml.DtdProcessing]::Prohibit
    $settings.XmlResolver = $null
    $settings.MaxCharactersInDocument = 16384
    $settings.IgnoreWhitespace = $true
    $stream = [IO.MemoryStream]::new($Bytes, $false)
    $reader = [Xml.XmlReader]::Create($stream, $settings)
    try {
        $xml = [Xml.XmlDocument]::new()
        $xml.XmlResolver = $null
        $xml.Load($reader)
    } finally {
        $reader.Dispose()
        $stream.Dispose()
    }

    # Compare the complete parsed document against the sole permitted label template.
    # Retain comments and processing instructions so extra nodes cannot disappear.
    if ($xml.PSBase.FirstChild.NodeType -eq [Xml.XmlNodeType]::XmlDeclaration) {
        [void]$xml.RemoveChild($xml.PSBase.FirstChild)
    }
    $expected = '<CheatTable CheatEngineTableVersion="45"><CheatEntries>'
    foreach ($round in $Rounds) {
        $label = '"AgentOS round {0} | value {1} | candidates {2}"' -f $round.round, $round.value, $round.candidates
        $expected += '<CheatEntry><ID>{0}</ID><Description>{1}</Description><GroupHeader>1</GroupHeader></CheatEntry>' -f $round.round, $label
    }
    $expected += '</CheatEntries><UserdefinedSymbols /></CheatTable>'
    $expanded = $expected.Replace('<UserdefinedSymbols />', '<UserdefinedSymbols></UserdefinedSymbols>')
    if (!$expected.Equals($xml.PSBase.OuterXml) -and !$expanded.Equals($xml.PSBase.OuterXml)) {
        throw 'AgentOS.CT does not match the version 45 label-only template or the observed rounds.'
    }
}

$evidence = [ordered]@{
    ok = $false
    check = 'synthetic-files-and-ct-labels'
    ce_executed = $false
    files = @()
    rounds = @()
}
try {
    $root = (Get-Item -LiteralPath $Directory).FullName
    $values = @(42, 37, 51, 29)
    $counts = @(8, 3, 1, 1)
    $slots = 0..63
    $names = @('01.bin', '02.bin', '03.bin', '04.bin', 'AgentOS.CT')
    foreach ($name in $names) {
        $path = Join-Path $root $name
        $isTable = $name -ceq 'AgentOS.CT'
        $limit = if ($isTable) { 16384 } else { 256 }
        [byte[]]$bytes = Read-LabSample $path $limit
        $hash = [Security.Cryptography.SHA256]::Create()
        try {
            $digest = [BitConverter]::ToString($hash.ComputeHash($bytes)).Replace('-', '').ToLowerInvariant()
        } finally { $hash.Dispose() }
        $evidence.files += [ordered]@{ name = $name; bytes = $bytes.Length; sha256 = $digest }

        if ($isTable) {
            Assert-LabTable $bytes $evidence.rounds
            $evidence.table_version = 45
            $evidence.label_only = $true
            continue
        }
        if ($bytes.Length -ne 256) { throw "$name must contain exactly 64 little-endian UInt32 values." }
        $index = $evidence.rounds.Count
        # BinaryReader.ReadUInt32 is little-endian. Only survivors advance to the next round.
        $reader = [IO.BinaryReader]::new([IO.MemoryStream]::new($bytes, $false))
        try {
            $slots = @(foreach ($slot in $slots) {
                $reader.BaseStream.Position = 4 * $slot
                if ($reader.ReadUInt32() -eq $values[$index]) { $slot }
            })
        } finally { $reader.Dispose() }
        $evidence.rounds += [ordered]@{
            round = $index + 1
            value = $values[$index]
            candidates = $slots.Count
            slots_zero_based = $slots
        }
        if ($slots.Count -ne $counts[$index]) { throw "Unexpected candidate count in $name." }
    }
    foreach ($file in $evidence.files) {
        $path = Join-Path $root $file.name
        $file.sha256_after = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($file.sha256_after -cne $file.sha256) { throw "Sample changed during verification: $($file.name)" }
    }
    $evidence.slot_zero_based = $slots[0]
    $evidence.byte_offset = 4 * $slots[0]
    $evidence.hashes_unchanged = $true
    $evidence.ok = $true
} catch {
    $evidence.error = $_.Exception.Message
}
$evidence | ConvertTo-Json -Depth 6
if (!$evidence.ok) { exit 1 }
