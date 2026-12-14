# Item 9 of issue #976: what kind of file each provider program's PATH entry is, and whether it
# starts by full path from the plugin start. Run it through a hidden console.
$root = Split-Path -Parent $PSScriptRoot
$probe = Join-Path $root 'target\release\plugprobe.exe'
$out = Join-Path $root 'results\programs'
New-Item -ItemType Directory -Force $out | Out-Null
$env:PATH = [Environment]::GetEnvironmentVariable('PATH', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('PATH', 'User')
& $probe pathwalk devtunnel.exe ngrok.exe tailscale.exe ssh.exe > (Join-Path $out 'pathwalk.json')
$links = "$env:LOCALAPPDATA\Microsoft\WinGet\Links"
$apps = "$env:LOCALAPPDATA\Microsoft\WindowsApps"
$runs = [ordered]@{
    'winget-devtunnel-version' = @("$links\devtunnel.exe", '--version')
    'winget-ngrok-version'     = @("$links\ngrok.exe", 'version')
    'winget-ngrok-config'      = @("$links\ngrok.exe", 'config check')
    'store-ngrok-version'      = @("$apps\ngrok.exe", 'version')
    'store-ngrok-config'       = @("$apps\ngrok.exe", 'config check')
}
foreach ($name in $runs.Keys) {
    $exe, $rest = $runs[$name]
    & $probe run --label "programs/$name" --end job --timeout 60 -- --scenario provider --exe $exe `
        --cmd "`"$exe`" $rest" --log (Join-Path $out $name) --wait-ms 20000 --stop wait > (Join-Path $out "$name.jsonl")
}
