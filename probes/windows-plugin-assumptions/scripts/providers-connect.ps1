# Item 2 of issue #976, the rest: Ctrl+Break to `devtunnel connect`. It needs a running host, so
# one probe holds `devtunnel host` for 70 seconds while others start and stop the connect.
# Run it through a hidden console, after `devtunnel user login`.
$root = Split-Path -Parent $PSScriptRoot
$probe = Join-Path $root 'target\release\plugprobe.exe'
$out = Join-Path $root 'results\providers'
$dt = "$env:LOCALAPPDATA\Microsoft\WinGet\Links\devtunnel.exe"
& $dt create climon2-probe-976 *> (Join-Path $out 'devtunnel-create-2.txt')
& $dt port create climon2-probe-976 -p 18080 *>> (Join-Path $out 'devtunnel-create-2.txt')
$arguments = "run --end job --timeout 120 -- --scenario provider --exe $dt --cmd `"$dt host climon2-probe-976`" " +
    "--log `"$out\devtunnel-host-for-connect`" --wait-ms 70000 --stop break"
$hostRun = Start-Process $probe -ArgumentList $arguments -PassThru -NoNewWindow `
    -RedirectStandardOutput (Join-Path $out 'devtunnel-host-for-connect.jsonl')
Start-Sleep -Seconds 12
foreach ($round in 1..3) {
    & $probe run --label "providers/devtunnel-connect-$round" --end job --timeout 120 -- --scenario provider --exe $dt `
        --cmd "`"$dt`" connect climon2-probe-976" --log (Join-Path $out "devtunnel-connect-$round") --wait-ms 10000 `
        --stop break --poll-exe $dt --poll-arg show --poll-arg climon2-probe-976 --poll-ms 5000 `
        > (Join-Path $out "devtunnel-connect-$round.jsonl")
}
$hostRun.WaitForExit()
& $dt show climon2-probe-976 *> (Join-Path $out 'devtunnel-after.txt')
& $dt delete climon2-probe-976 -f *>> (Join-Path $out 'devtunnel-after.txt')
& $dt list *>> (Join-Path $out 'devtunnel-after.txt')
