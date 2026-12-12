[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $DebianArchive,
    [Parameter(Mandatory)] [string] $FedoraArchive,
    [Parameter(Mandatory)] [string] $FixtureRoot
)

$ErrorActionPreference = 'Stop'
$env:WSL_UTF8 = '1'
$root = [IO.Path]::GetFullPath($FixtureRoot)
if (Test-Path -LiteralPath $root) { throw 'Fixture root already exists.' }
$cases = @(
    @{name='AgentOS-Env-Debian025'; archive=$DebianArchive; leaf='debian'; sha='54ae9782e24f4abba5eebc5cc388f983b590abb011b69f20e0e592240bb7a698'}
    @{name='AgentOS-Env-Fedora025'; archive=$FedoraArchive; leaf='fedora'; sha='d20e476140d4cb121b85b1ad2b8fd6bf9fc2750140a7212ad4051ae3c6bd1e23'}
)
$inventory = @(& wsl.exe --list --quiet | ForEach-Object { $_.Replace([string][char]0,'').Trim() })
if ($LASTEXITCODE) { throw 'Could not enumerate registered WSL distributions.' }
foreach ($case in $cases) {
    if ($inventory -contains $case.name) { throw "Already registered: $($case.name)" }
    if ((Get-FileHash -LiteralPath $case.archive -Algorithm SHA256).Hash -ine $case.sha) {
        throw "Root filesystem hash mismatch for $($case.name)."
    }
}
New-Item -ItemType Directory -Path $root,(Join-Path $root 'evidence') | Out-Null
foreach ($case in $cases) {
    $into = Join-Path $root $case.leaf
    New-Item -ItemType Directory -Path $into | Out-Null
    $archive = (Resolve-Path -LiteralPath $case.archive).Path
    & wsl.exe --import $case.name $into $archive --version 2
    if ($LASTEXITCODE) { throw "WSL import failed: $($case.name)" }
}
$cases | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $root 'evidence/rootfs-provenance.json') -Encoding utf8
$script = [string]::Join([char]10, @(
    'set -eu',
    '/usr/sbin/useradd --create-home --uid 1000 --shell /bin/sh laboperator',
    'printf ''[user]\ndefault=laboperator\n'' > /etc/wsl.conf',
    '# end'
))
$script | & wsl.exe --distribution AgentOS-Env-Debian025 --user root --exec /bin/sh -s
if ($LASTEXITCODE) { throw 'Could not prepare the non-root Linux test user.' }
& wsl.exe --terminate AgentOS-Env-Debian025
if ($LASTEXITCODE) { throw 'Could not apply the dedicated test default user.' }
$uid = @(& wsl.exe --distribution AgentOS-Env-Debian025 --exec /usr/bin/id -u)
if ($LASTEXITCODE -or $uid[-1].Trim() -ne '1000') { throw 'Expected a non-root default user.' }
$uid | Set-Content -LiteralPath (Join-Path $root 'evidence/default-guest-uid.txt') -Encoding utf8
& wsl.exe --distribution AgentOS-Env-Debian025 --user root --exec /usr/bin/apt-get -o Acquire::Retries=1 -o Acquire::http::Timeout=30 update 2>&1 |
    Tee-Object -LiteralPath (Join-Path $root 'evidence/debian-signed-index-update.txt')
if ($LASTEXITCODE) { throw 'Could not fetch signed Debian repository indexes.' }
