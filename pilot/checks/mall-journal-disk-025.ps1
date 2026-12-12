[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $TestExecutable,
    [Parameter(Mandatory)][string] $OutputFile
)

$ErrorActionPreference = 'Stop'
$env:WSL_UTF8 = '1'
$test = Get-Item -LiteralPath $TestExecutable
$out = [IO.Path]::GetFullPath($OutputFile)
if ($test.Name -notmatch '^agentos_mall_adapter-[a-f0-9]+\.exe$' -or $test.PSIsContainer) {
    throw 'Supply the AgentOS Mall Rust unit-test executable emitted by cargo test --no-run.'
}
if (Test-Path -LiteralPath $out) { throw 'Use a new output file for the disk fault test.' }
$guest = @('--distribution','AgentOS-Mall-Hardening-025','--user','root','--exec')
$setup = @'
set -eu
test "$(cat /opt/agentos-mall/dedicated-distro)" = AgentOS-Mall-Hardening-025
base=/mnt/agentos-mall-disk-025
mkdir -m 0700 -p "$base"
test -z "$(find "$base" -mindepth 1 -maxdepth 1 -print)"
test -z "$(grep -F ' /mnt/agentos-mall-disk-025 ' /proc/mounts || true)"
mount -t tmpfs -o size=128k,nr_inodes=32,mode=0700,nodev,nosuid,noexec agentos-mall-disk-025 "$base"
printf 'agentos-mall-disk-025\n' > "$base/.owned"
# end
'@
$setup | & wsl.exe @guest /bin/sh -s
if ($LASTEXITCODE) { throw 'Cannot mount the bounded disposable fault volume.' }
try {
    $blocks = @(& wsl.exe @guest df -kP /mnt/agentos-mall-disk-025)
    if ($LASTEXITCODE -or !($blocks -match '^agentos-mall-disk-025\s+128\s+')) { throw 'Unexpected scratch byte limit.' }
    $inodes = @(& wsl.exe @guest df -iP /mnt/agentos-mall-disk-025)
    if ($LASTEXITCODE -or !($inodes -match '^agentos-mall-disk-025\s+32\s+')) { throw 'Unexpected scratch inode limit.' }
    @($blocks; $inodes) | Set-Content -LiteralPath $out -Encoding utf8
    & $test.FullName --ignored --exact journal::tests::real_disk_exhaustion_preserves_last_published_record --nocapture 2>&1 |
        Tee-Object -Variable observed
    $rc = $LASTEXITCODE
    $observed | Add-Content -LiteralPath $out -Encoding utf8
    if ($rc) { throw "Journal disk fault test returned $rc." }
} finally {
    & wsl.exe @guest umount /mnt/agentos-mall-disk-025
    if ($LASTEXITCODE) { throw 'Cannot unmount disposable journal tmpfs.' }
}
