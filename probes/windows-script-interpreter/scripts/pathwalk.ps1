# Measurements 1 and 2 of issue #980: what a PATH walk finds, and the file check.
#   pwsh -File pathwalk.ps1 -Install <results subfolder> [-Without <regex of PATH entries to drop>]
param([Parameter(Mandatory)] [string] $Install, [string] $Without)
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root "results\$Install"
New-Item -ItemType Directory -Force $out | Out-Null
$user = [Environment]::GetEnvironmentVariable('PATH', 'User')
$machine = [Environment]::GetEnvironmentVariable('PATH', 'Machine')
# A new process gets the system part, then the user part.
$env:PATH = "$machine;$user"
if ($Without) { $env:PATH = (($env:PATH -split ';') | Where-Object { $_ -and $_ -notmatch $Without }) -join ';' }
@("SYSTEM PATH", ($machine -split ';'), "", "USER PATH", ($user -split ';'), "", "PATH WALKED", ($env:PATH -split ';')) |
    ForEach-Object { $_ } | Set-Content (Join-Path $out 'path.txt')
& (Join-Path $root 'target\release\scriptprobe.exe') pathwalk python.exe python3.exe py.exe node.exe pymanager.exe python3.13.exe python3.14.exe > (Join-Path $out 'pathwalk.json')
