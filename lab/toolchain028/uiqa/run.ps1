# PowerShell 7, Windows, Node 24. Start a disposable Studio on a separate,
# non-interactive desktop. Never enumerate or switch to the user's desktop.
[CmdletBinding()]
param([switch]$ColdStartOnly)
$ErrorActionPreference = 'Stop'
$base = Join-Path $env:LOCALAPPDATA 'AgentOS-Discovery-Lab\integration-028'
$testDir = Join-Path $base 'own-ui-test'
$run = [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssfffZ')
$dest = Join-Path $testDir $run
$profile = Join-Path $dest 'webview-profile'
$report = Join-Path $PSScriptRoot "receipt-$run.json"
$procLog = Join-Path $PSScriptRoot "process-$run.json"
$identity = "StudioQA" + [Guid]::NewGuid().ToString('N')
$evidence = [ordered]@{ run = $run; separateDesktop = $false; disposableProfile = $true; hashes = @{} }
$names = 'AgentOS-Studio.exe','WebView2Loader.dll'
if ((Test-Path -LiteralPath $testDir) -and ((Get-Item -LiteralPath $testDir).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Refuse to follow redirected QA directory'
}
New-Item -ItemType Directory -Path $dest | Out-Null
foreach ($name in $names) {
    $source = Join-Path $base "studio-build\release\$name"
    $out = Join-Path $dest $name
    Copy-Item -LiteralPath $source -Destination $out
    $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $out).Hash
    if ($digest -ne (Get-FileHash -Algorithm SHA256 -LiteralPath $source).Hash) { throw 'Test binary changed during copy' }
    $evidence.hashes[$name] = $digest
}
$hurl = Join-Path $base 'contracts\bin\hurl.exe'
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $hurl).Hash
if ($hash -ne '3cddd64d05e0ca36b51bf5e9ac4b2468b4d823db3241f2b897b937f36992027c') { throw 'Unexpected Hurl binary' }
$evidence.hashes['hurl.exe'] = $hash
$testExe = Join-Path $dest $names[0]
$nodeExe = Join-Path $env:ProgramFiles 'nodejs\node.exe'
if (-not ('StudioQaDesktop' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
public sealed class StudioQaDesktop : IDisposable {
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct Startup {
        public int cb;
        public string reserved, desktop, title;
        public int x,y,w,h,charsX,charsY,fill,flags;
        public short show,reserved2;
        public IntPtr reserved3,stdin,stdout,stderr;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Proc { public IntPtr handle, thread; public uint pid, tid; }
    [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CreateDesktop(string name, IntPtr dev, IntPtr mode, uint flags, uint access, IntPtr sa);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr d);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool CreateProcess(string exe, string line, IntPtr pa, IntPtr ta, bool inherit, uint flags, IntPtr env, string cwd, ref Startup info, out Proc pi);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr h, uint timeout);
    [DllImport("kernel32.dll")] static extern bool TerminateProcess(IntPtr h,uint exitCode);
    delegate bool Callback(IntPtr wnd, IntPtr value);
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop,Callback callback,IntPtr param);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr wnd, out uint pid);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, System.Text.StringBuilder text, int max);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool PostMessage(IntPtr hwnd,uint msg,IntPtr w,IntPtr l);
    IntPtr desk;
    Proc proc;
    public bool NormalExit { get; private set; }
    public bool Exited { get; private set; }
    public bool ClosePosted { get; private set; }
    public StudioQaDesktop(string name, string file, string cwd) {
        desk = CreateDesktop(name, IntPtr.Zero, IntPtr.Zero, 0, 0x000F01FF, IntPtr.Zero);
        if (desk == IntPtr.Zero) throw new Win32Exception(Marshal.GetLastWin32Error());
        var init = new Startup { cb=Marshal.SizeOf<Startup>(), desktop=name };
        if (!CreateProcess(file, null, IntPtr.Zero, IntPtr.Zero, false, 0, IntPtr.Zero, cwd, ref init, out proc)) {
            int err=Marshal.GetLastWin32Error();
            CloseDesktop(desk);
            throw new Win32Exception(err);
        }
        CloseHandle(proc.thread);
    }
    public void Dispose() {
        if (desk == IntPtr.Zero) return;
        if (WaitForSingleObject(proc.handle, 0) != 0) {
            EnumDesktopWindows(desk, (wnd, ignore) => {
                uint owner;
                GetWindowThreadProcessId(wnd,out owner);
                if (owner==proc.pid) {
                    var title = new System.Text.StringBuilder(128);
                    GetWindowText(wnd,title,title.Capacity);
                    if (title.ToString()=="AgentOS Studio") {
                        ClosePosted=PostMessage(wnd,0x0010,IntPtr.Zero,IntPtr.Zero);
                        return false;
                    }
                }
                return true;
            }, IntPtr.Zero);
        }
        NormalExit=WaitForSingleObject(proc.handle, 6000)==0;
        if (!NormalExit) TerminateProcess(proc.handle, 1);
        Exited=WaitForSingleObject(proc.handle, 3000)==0;
        CloseHandle(proc.handle);
        CloseDesktop(desk);
        desk=IntPtr.Zero;
    }
}
'@
}
$vars = @{
    WEBVIEW2_USER_DATA_FOLDER=$profile
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=0 --remote-debugging-address=127.0.0.1 --disable-background-networking --disable-sync --no-first-run'
    NODE_OPTIONS=$null
    NODE_PATH=$null
}
$previous = @{}
$desktop = $null
try {
    foreach ($name in $vars.Keys) {
        $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        [Environment]::SetEnvironmentVariable($name, $vars[$name], 'Process')
    }
    $desktop = [StudioQaDesktop]::new($identity, $testExe, $dest)
    $evidence.separateDesktop = $true
    $mode = if ($ColdStartOnly) { 'cold-start-only' } else { 'tool-center' }
    & $nodeExe (Join-Path $PSScriptRoot 'studio.mjs') $profile $report $hurl $mode
    $evidence.testExitCode = $LASTEXITCODE
} finally {
    if ($desktop) {
        $desktop.Dispose()
        $evidence.closePosted = $desktop.ClosePosted
        $evidence.normalExit = $desktop.NormalExit
        $evidence.exited = $desktop.Exited
    }
    foreach ($name in $previous.Keys) {
        [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process')
    }
    $evidence | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 -LiteralPath $procLog
}
if (-not $evidence.exited -or $evidence.testExitCode -ne 0) { throw 'Studio QA did not complete. See its isolated logs.' }
