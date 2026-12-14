# What `ngrok` and `devtunnel host` do from the plugin start before anybody has signed in.
$root = Split-Path -Parent $PSScriptRoot
$probe = Join-Path $root 'target\release\plugprobe.exe'
$out = Join-Path $root 'results\providers-not-signed-in'
New-Item -ItemType Directory -Force $out | Out-Null
$runs = [ordered]@{
    'ngrok-winget' = @("$env:LOCALAPPDATA\Microsoft\WinGet\Links\ngrok.exe", 'http 18080 --log stdout --log-format json')
    'ngrok-store'  = @("$env:LOCALAPPDATA\Microsoft\WindowsApps\ngrok.exe", 'http 18080 --log stdout --log-format json')
    'devtunnel-host' = @("$env:LOCALAPPDATA\Microsoft\WinGet\Links\devtunnel.exe", 'host -p 18080')
    'devtunnel-user-show' = @("$env:LOCALAPPDATA\Microsoft\WinGet\Links\devtunnel.exe", 'user show')
}
foreach ($name in $runs.Keys) {
    $exe, $rest = $runs[$name]
    & $probe run --label "not-signed-in/$name" --end job --timeout 60 -- --scenario provider --exe $exe `
        --cmd "`"$exe`" $rest" --log (Join-Path $out $name) --wait-ms 15000 --stop break > (Join-Path $out "$name.jsonl")
}
