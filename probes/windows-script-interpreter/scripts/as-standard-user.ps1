# Runs inside the standard-user account: measurements 3, 6 and 7 of issue #980.
# Started by the temporary workflow on the self-hosted runner, from a copy of
# the probe in a folder that account may write to.
$root = Split-Path -Parent $PSScriptRoot
$wa = "$env:LOCALAPPDATA\Microsoft\WindowsApps"
New-Item -ItemType Directory -Force "$root\results\standard-user" | Out-Null
& {
    whoami
    whoami /groups | Select-String 'Mandatory Label|Administrators'
    "WindowsApps ($wa):"
    Get-ChildItem $wa -ErrorAction SilentlyContinue | ForEach-Object Name
    "Packages registered for this user:"
    Get-AppxPackage *Python*, *DesktopAppInstaller* | ForEach-Object { "$($_.Name) $($_.Version)" }
} *> "$root\results\standard-user\env.txt"
$manager = (Get-ChildItem 'C:\Program Files\WindowsApps\PythonSoftwareFoundation.PythonManager_*' -Directory -ErrorAction SilentlyContinue |
    Select-Object -First 1).FullName
$targets = [ordered]@{
    'own-alias-python'       = "$wa\python.exe"
    'manager-package-python' = "$manager\python.exe"
    'node'                   = 'C:\Program Files\nodejs\node.exe'
}
foreach ($label in $targets.Keys) {
    $exe = $targets[$label]
    "$label -> $exe (exists: $(Test-Path -LiteralPath $exe))" >> "$root\results\standard-user\env.txt"
    $kind = if ($label -eq 'node') { 'node' } else { 'python' }
    $only = 'attr-job-raw', 'assign-job-raw', 'none-job-raw', 'assign-hostkill-raw', 'assign-stdin-raw' | ForEach-Object { "$label-$_" }
    & "$root\scripts\measure.ps1" -Install standard-user -Label $label -Exe $exe -Kind $kind -Only $only
}
& "$root\scripts\pathwalk.ps1" -Install standard-user
