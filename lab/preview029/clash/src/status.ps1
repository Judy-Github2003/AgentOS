$ErrorActionPreference='Stop'
$client=@(Get-Process -Name clash-verge -ErrorAction SilentlyContinue|Where-Object SessionId -eq ([Diagnostics.Process]::GetCurrentProcess().SessionId))
$core=@(Get-CimInstance -ClassName Win32_Process -Filter "Name='verge-mihomo.exe' OR Name='verge-mihomo-alpha.exe'" -Property Name,ParentProcessId,ProcessId,SessionId)
$svc=Get-CimInstance -ClassName Win32_Service -Filter "Name='clash_verge_service'" -Property Name,State,ProcessId
$win=Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings'
$port=$null
if($win.ProxyServer -match '^(?:https?://)?(?:127\.0\.0\.1|localhost|\[::1\]):([0-9]{1,5})$'){$port=[int]$Matches[1]}
$server=$null;$variant=$null;$owner=$null;$version=$null;$webview=$false
if($client.Count -eq 1){
 $version=$client[0].ProductVersion
 $webview=!!(Get-CimInstance -ClassName Win32_Process -Filter "ParentProcessId=$($client[0].Id) AND Name='msedgewebview2.exe'" -Property Name)
}
if($client.Count -eq 1 -and $core.Count -eq 1){
 $server=$core[0].ProcessId
 if($svc.State -eq 'Running' -and $core[0].ParentProcessId -eq $svc.ProcessId){$variant='production'}
 elseif ($core[0].ParentProcessId -eq $client[0].Id){$variant='sidecar-release'}
 if($variant){$owner=[Convert]::ToHexString([System.Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes([System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value))).ToLowerInvariant()}
}
$possessed=$null
if($port -and $port -le 65535 -and $server){
 $ls=@(Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction SilentlyContinue|Where-Object LocalAddress -In @('0.0.0.0','::','127.0.0.1','::1'))
 if($ls.Count){$possessed=(@($ls|Where-Object OwningProcess -ne $server).Count -eq 0)}
}
[ordered]@{owner=$owner;pid=$server;variant=$variant;facts=[ordered]@{
 observed=(Get-Date).ToString('o');clientCount=$client.Count;guiVersion=$version;webview2=$webview;serviceRunning=($svc.State -eq 'Running');coreCount=$core.Count;runtime=$variant;windowsManualProxy=($win.ProxyEnable -eq 1);pacPresent=!!$win.AutoConfigURL;loopbackProxyPort=$port;listenerOwnedByKernel=$possessed
}}|ConvertTo-Json -Compress -Depth 4
