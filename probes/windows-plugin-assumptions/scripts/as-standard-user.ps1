# Runs inside the standard-user account, from a copy of both probes that the account may
# write to: what issue #976 still needs from a standard token. Started by
# run-standard-user.ps1 as a secondary logon on the owner's desktop, in a hidden console.
$root = Split-Path -Parent $PSScriptRoot                 # ...\windows-plugin-assumptions
$other = Join-Path (Split-Path -Parent $root) 'windows-script-interpreter'
$out = Join-Path $root 'results\standard-user'
New-Item -ItemType Directory -Force $out | Out-Null
$wa = "$env:LOCALAPPDATA\Microsoft\WindowsApps"

& {
    whoami
    whoami /groups /fo csv | ConvertFrom-Csv | ForEach-Object { "$($_.'Group Name') | $($_.Attributes)" }
    "session: $((Get-Process -Id $PID).SessionId)"
    "USERPROFILE=$env:USERPROFILE"; "LOCALAPPDATA=$env:LOCALAPPDATA"; "TEMP=$env:TEMP"
    "WindowsApps ($wa):"
    Get-ChildItem $wa -ErrorAction SilentlyContinue | ForEach-Object Name
    "Packages registered for this user:"
    Get-AppxPackage *Python*, *DesktopAppInstaller* | ForEach-Object { "$($_.Name) $($_.Version)" }
} *> "$out\env.txt"

# 1. The script plugin of issue #980: job membership and endings.
$manager = (Get-ChildItem 'C:\Program Files\WindowsApps\PythonSoftwareFoundation.PythonManager_*' -Directory -ErrorAction SilentlyContinue |
    Select-Object -First 1).FullName
$targets = [ordered]@{
    'own-alias-python'       = "$wa\python.exe"
    'manager-package-python' = "$manager\python.exe"
    'classic-python'         = 'C:\c2runner\python313\python.exe'
    'node'                   = 'C:\Program Files\nodejs\node.exe'
}
foreach ($label in $targets.Keys) {
    $exe = $targets[$label]
    $there = Test-Path -LiteralPath $exe
    "$label -> $exe (exists: $there)" >> "$out\env.txt"
    if (-not $there) { continue }
    $kind = if ($label -eq 'node') { 'node' } else { 'python' }
    $only = 'attr-job-raw', 'assign-job-raw', 'none-job-raw', 'assign-hostkill-raw', 'assign-stdin-raw' | ForEach-Object { "$label-$_" }
    & "$other\scripts\measure.ps1" -Install standard-user -Label $label -Exe $exe -Kind $kind -Only $only
}
& "$other\scripts\pathwalk.ps1" -Install standard-user

# 2. Tailscale as a second Windows user: the text of each answer.
$ts = 'C:\Program Files\Tailscale\tailscale.exe'
$commands = [ordered]@{
    'status'       = 'status'
    'serve-status' = 'serve status --json'
    'serve-https'  = 'serve --https=8443 http://127.0.0.1:18080'
    'serve-tcp'    = 'serve --tcp=18081 tcp://127.0.0.1:18080'
    'funnel'       = 'funnel --https=8443 http://127.0.0.1:18080'
}
foreach ($name in $commands.Keys) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process $ts -ArgumentList $commands[$name] -NoNewWindow -PassThru `
        -RedirectStandardOutput "$out\tailscale-$name.out.txt" -RedirectStandardError "$out\tailscale-$name.err.txt"
    $ended = $p.WaitForExit(10000)
    if (-not $ended) { $p.Kill(); $p.WaitForExit() }
    "tailscale $($commands[$name]) -> $(if ($ended) { "exit $($p.ExitCode) after $($watch.ElapsedMilliseconds) ms" } else { 'still running after 10 s, killed' })" >> "$out\tailscale.txt"
}

# 3. The file check, on what a standard user makes in its own profile and under C:\.
$climonHome = "$env:LOCALAPPDATA\climon2"
New-Item -ItemType Directory -Force $climonHome | Out-Null
$shared = 'C:\climon2-probe-shared-standard'
New-Item -ItemType Directory -Force $shared *>> "$out\env.txt"
Copy-Item "$root\target\release\plugprobe.exe" "$shared\climon2-transport-probe.exe" -Force *>> "$out\env.txt"
& "$PSScriptRoot\filecheck-part.ps1" -Tag standard-user -Name plugins -Make -Inspect @(
    $climonHome, "$climonHome\plugins", "$climonHome\plugins\climon2-transport-probe.exe",
    $shared, "$shared\climon2-transport-probe.exe") *>> "$out\env.txt"
'done' >> "$out\env.txt"
