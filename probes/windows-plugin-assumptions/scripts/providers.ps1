# Item 2 of issue #976: Ctrl+Break to `ngrok`, `devtunnel host` and `devtunnel connect`, each the
# head of its own process group in the plugin's hidden console. Run it through a hidden console,
# after `devtunnel user login` and `ngrok config add-authtoken <token>` (both ngrok builds).
$root = Split-Path -Parent $PSScriptRoot
$probe = Join-Path $root 'target\release\plugprobe.exe'
$out = Join-Path $root 'results\providers'
New-Item -ItemType Directory -Force $out | Out-Null
$links = "$env:LOCALAPPDATA\Microsoft\WinGet\Links"
$apps = "$env:LOCALAPPDATA\Microsoft\WindowsApps"
$dt = "$links\devtunnel.exe"
function Run([string] $Name, [string] $Exe, [string] $Rest, [string] $Ready, [string[]] $Poll, [string] $End = 'job', [string] $Stop = 'break') {
    $extra = @()
    if ($Poll) { $extra += '--poll-exe', $Poll[0]; $Poll[1..($Poll.Count - 1)] | ForEach-Object { $extra += '--poll-arg', $_ }; $extra += '--poll-ms', '6000' }
    & $probe run --label "providers/$Name" --end $End --timeout 120 -- --scenario provider --exe $Exe `
        --cmd "`"$Exe`" $Rest" --log (Join-Path $out $Name) --wait-ms 30000 --ready-text $Ready --stop $Stop @extra `
        > (Join-Path $out "$Name.jsonl")
}
foreach ($build in @(@('winget', "$links\ngrok.exe"), @('store', "$apps\ngrok.exe"))) {
    foreach ($round in 1..3) {
        Run "ngrok-$($build[0])-$round" $build[1] 'http 18080 --log stdout --log-format json' 'started tunnel'
    }
}
& $dt --version *> (Join-Path $out 'devtunnel-version.txt')
& $dt user show *> (Join-Path $out 'devtunnel-user.txt')
& $dt create climon2-probe-976 *> (Join-Path $out 'devtunnel-create.txt')
& $dt port create climon2-probe-976 -p 18080 *>> (Join-Path $out 'devtunnel-create.txt')
foreach ($round in 1..3) {
    Run "devtunnel-host-$round" $dt 'host climon2-probe-976' 'Ready to accept connections' @($dt, 'show', 'climon2-probe-976')
}
# connect needs a running host: one host held by a first probe while a second stops the connect.
$hostRun = Start-Process $probe -ArgumentList @('run', '--end', 'job', '--timeout', '120', '--', '--scenario', 'provider', '--exe', $dt,
    '--cmd', "`"$dt`" host climon2-probe-976", '--log', (Join-Path $out 'devtunnel-host-for-connect'), '--wait-ms', '60000', '--stop', 'break') `
    -RedirectStandardOutput (Join-Path $out 'devtunnel-host-for-connect.jsonl') -PassThru -NoNewWindow
Start-Sleep -Seconds 15
foreach ($round in 1..3) {
    Run "devtunnel-connect-$round" $dt 'connect climon2-probe-976' 'Ready to accept connections' @($dt, 'show', 'climon2-probe-976')
}
$hostRun.WaitForExit()
& $dt show climon2-probe-976 *> (Join-Path $out 'devtunnel-after.txt')
& $dt delete climon2-probe-976 -f *>> (Join-Path $out 'devtunnel-after.txt')
