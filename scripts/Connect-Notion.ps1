#Requires -Version 5.1
# Local one-time setup. Never pass a literal token on the command line.
[CmdletBinding()]
param([Security.SecureString]$Token)
$ErrorActionPreference = 'Stop'
$studio = Join-Path $PSScriptRoot 'AgentOS-Studio.exe'
if (!(Test-Path -LiteralPath $studio -PathType Leaf)) { throw 'Keep this file beside AgentOS-Studio.exe.' }

function Invoke-NotionStudioApi([string]$Method, [Security.SecureString]$Secret) {
    $process = [Diagnostics.Process]::new()
    try {
        $options = $process.StartInfo
        $options.FileName = $studio
        $options.WorkingDirectory = $PSScriptRoot
        $options.UseShellExecute = $false
        $options.CreateNoWindow = $true
        $options.RedirectStandardInput = $true
        $options.RedirectStandardOutput = $true
        $options.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
        $options.Arguments = "--api notion.$Method"
        if ($null -ne $Secret) { $options.Arguments += ' --stdin' }
        if (!$process.Start()) { throw 'Could not start AgentOS Studio.' }
        if ($null -ne $Secret) {
            # One ASCII byte per token character. No managed plaintext string.
            $ptr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($Secret)
            try {
                for ($i = 0; $i -lt $Secret.Length; $i++) {
                    $ch = [Runtime.InteropServices.Marshal]::ReadInt16($ptr, $i * 2)
                    if ($ch -lt 33 -or $ch -gt 126) { throw 'Invalid token characters.' }
                }
                for ($i = 0; $i -lt $Secret.Length; $i++) {
                    $process.StandardInput.BaseStream.WriteByte([byte][Runtime.InteropServices.Marshal]::ReadInt16($ptr,$i*2))
                }
            } finally {
                [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($ptr)
            }
        }
        $process.StandardInput.Close()
        $response = $process.StandardOutput.ReadToEnd()
        $process.WaitForExit()
        if (!$response) { throw 'No response from Studio.' }
        $record = $response | ConvertFrom-Json
        if (!$record.ok -or $process.ExitCode -ne 0) { throw $record.error.message }
        return $record.result
    } finally {
        $process.Dispose()
    }
}
$current = Invoke-NotionStudioApi 'status'
if ($current.configured) {
    if ($null -ne $Token) { throw 'Connection already configured. Refusing replacement.' }
    Invoke-NotionStudioApi 'test'
} else {
    $localPrompt = $null -eq $Token
    if ($localPrompt) { $Token = Read-Host 'Notion API token (hidden)' -AsSecureString }
    try {
        if ($Token.Length -lt 12 -or $Token.Length -gt 512) { throw 'Invalid token length.' }
        Invoke-NotionStudioApi 'connect' $Token
    } finally {
        if ($localPrompt) { $Token.Dispose() }
    }
}
Invoke-NotionStudioApi 'sync'
