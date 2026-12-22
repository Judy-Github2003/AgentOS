#Requires -Version 7.4
[CmdletBinding()]
param([Parameter(Mandatory)][string]$OutDir,[string]$Cache)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$root=[IO.Path]::GetFullPath($OutDir,$PWD.Path)
if(Test-Path -LiteralPath $root){throw "Use an empty, new output directory"}
if($Cache){$Cache=(Resolve-Path -LiteralPath $Cache).Path}
[void][IO.Directory]::CreateDirectory("$root\wheels")
function Get-LockedFile([string]$Leaf,[string]$Digest,[string]$Relative,[scriptblock]$GetUrl) {
  $dest=Join-Path $root $Relative
  if($Cache -and (Test-Path -LiteralPath (Join-Path $Cache $Relative))) {
    [IO.File]::Copy((Join-Path $Cache $Relative),$dest,$false)
  } else {
    $url=(& $GetUrl)
    if(([uri]$url).Scheme -ne 'https' -or ([uri]$url).Host -notin @('www.python.org','files.pythonhosted.org')){throw "Unexpected source for $Leaf"}
    Invoke-WebRequest -Uri $url -OutFile $dest -MaximumRetryCount 2
  }
  if((Get-FileHash -LiteralPath $dest -Algorithm SHA256).Hash -ne $Digest){throw "SHA-256 mismatch for $Leaf"}
}
$embed="python-3.13.12-embed-amd64.zip"
Get-LockedFile $embed '76F238F606250C87C6BEAC75DCCD35EE99070A13490555936ABB6CB64ECCE3D0' $embed { "https://www.python.org/ftp/python/3.13.12/$embed" }
Expand-Archive -LiteralPath "$root\$embed" -DestinationPath "$root\python"
[IO.File]::Copy("$PSScriptRoot\python313._pth","$root\python\python313._pth",$true)
$lock=Get-Content "$PSScriptRoot\wheels.lock.json" -Raw|ConvertFrom-Json -AsHashtable
foreach($leaf in $lock.Keys) {
  if($leaf -notmatch '^[A-Za-z0-9._+-]+\.whl$'){throw "Invalid wheel name"}
  $pkg,$version,$suffix=$leaf -split '-',3
  Get-LockedFile $leaf $lock[$leaf] "wheels\$leaf" {
    $metadata=Invoke-RestMethod "https://pypi.org/pypi/$pkg/$version/json" -MaximumRetryCount 2
    $files=@($metadata.urls|Where-Object {$_.filename -ceq $leaf -and $_.digests.sha256 -eq $lock[$leaf]})
    if($files.Count -ne 1){throw "Locked wheel is missing from PyPI: $leaf"}
    $files[0].url
  }
}
Copy-Item -LiteralPath "$PSScriptRoot\wheels.lock.json" -Destination $root
Copy-Item -LiteralPath "$PSScriptRoot\licenses" -Destination "$root\licenses" -Recurse
& "$root\python\python.exe" -I -B "$PSScriptRoot\materialize.py" $root
& "$root\python\python.exe" -I -B "$PSScriptRoot\verify-runtime.py"