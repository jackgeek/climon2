# Item 5 of issue #976: foreground `tailscale serve` and `tailscale funnel` from the plugin start,
# ended by TerminateProcess, with `tailscale serve status --json` asked until it changes.
# Run it through a hidden console.
$root = Split-Path -Parent $PSScriptRoot
$probe = Join-Path $root 'target\release\plugprobe.exe'
$out = Join-Path $root 'results\tailscale'
New-Item -ItemType Directory -Force $out | Out-Null
$ts = 'C:\Program Files\Tailscale\tailscale.exe'
& $ts version > (Join-Path $out 'version.txt')
& $ts serve status --json > (Join-Path $out 'status-before.json')
$modes = [ordered]@{
    'serve-https' = 'serve --https=8443 http://127.0.0.1:18080'
    'serve-tcp'   = 'serve --tcp=18081 tcp://127.0.0.1:18080'
    'funnel'      = 'funnel --https=8443 http://127.0.0.1:18080'
}
foreach ($mode in $modes.Keys) {
    foreach ($round in 1..3) {
        & $probe run --label "tailscale/$mode-$round" --end job --timeout 90 -- --scenario provider `
            --exe $ts --cmd "`"$ts`" $($modes[$mode])" --log (Join-Path $out "$mode-$round") `
            --wait-ms 6000 --stop kill --poll-exe $ts --poll-arg serve --poll-arg status --poll-arg --json --poll-ms 4000 `
            > (Join-Path $out "$mode-$round.jsonl")
    }
}
& $ts serve status --json > (Join-Path $out 'status-after.json')
