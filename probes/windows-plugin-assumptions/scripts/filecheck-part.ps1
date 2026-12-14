# One token's part of item 10 of issue #976. -Make creates <home>\<Name> through the shell (as
# Explorer's New folder does) and copies a file into it with the shell's copy engine.
param([Parameter(Mandatory)] [string] $Tag, [string] $Name, [switch] $Make, [string[]] $Inspect)
$root = Split-Path -Parent $PSScriptRoot
$probe = Join-Path $root 'target\release\plugprobe.exe'
$out = Join-Path $root 'results\filecheck'
New-Item -ItemType Directory -Force $out | Out-Null
$climonHome = "$env:LOCALAPPDATA\climon2"
& "$env:SystemRoot\System32\whoami.exe" /groups /fo csv | ConvertFrom-Csv | Where-Object { $_.'Group Name' -match 'Mandatory Label|Administrators' } |
    ForEach-Object { "$($_.'Group Name') | $($_.Attributes)" } | Set-Content (Join-Path $out "$Tag-token.txt")
if ($Make) {
    $shell = New-Object -ComObject Shell.Application
    $shell.NameSpace($climonHome).NewFolder($Name)
    $source = Join-Path $env:TEMP 'climon2-transport-probe.exe'
    Copy-Item $probe $source -Force
    $shell.NameSpace((Join-Path $climonHome $Name)).CopyHere($source, 0x614)
    Start-Sleep -Seconds 3
}
& $probe inspect @Inspect > (Join-Path $out "$Tag.jsonl")
