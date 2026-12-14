# Item 5 again, from a token whose Administrators group is deny-only (`runas /trustlevel:0x20000`):
#   runas /trustlevel:0x20000 "pwsh -NoProfile -File tailscale-filtered.ps1"
$root = Split-Path -Parent $PSScriptRoot
$probe = Join-Path $root 'target\release\plugprobe.exe'
$out = Join-Path $root 'results\tailscale'
$ts = 'C:\Program Files\Tailscale\tailscale.exe'
& "$env:SystemRoot\System32\whoami.exe" /groups /fo csv | ConvertFrom-Csv | Where-Object { $_.'Group Name' -match 'Mandatory Label|Administrators' } |
    ForEach-Object { "$($_.'Group Name') | $($_.Attributes)" } | Set-Content (Join-Path $out 'filtered-token.txt')
$modes = [ordered]@{ 'serve-https' = 'serve --https=8443 http://127.0.0.1:18080'; 'serve-tcp' = 'serve --tcp=18081 tcp://127.0.0.1:18080' }
foreach ($mode in $modes.Keys) {
    & $probe run --label "tailscale/filtered-$mode" --end job --timeout 90 -- --scenario provider `
        --exe $ts --cmd "`"$ts`" $($modes[$mode])" --log (Join-Path $out "filtered-$mode") `
        --wait-ms 6000 --stop kill --poll-exe $ts --poll-arg serve --poll-arg status --poll-arg --json --poll-ms 4000 `
        > (Join-Path $out "filtered-$mode.jsonl")
}
