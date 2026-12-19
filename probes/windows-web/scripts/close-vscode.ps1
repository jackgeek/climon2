# Probe 3 in VS Code's integrated terminal, as #545 ran its close probe
# there: a folder-open task starts the `views-serve` chain, then the VS Code
# window is sent WM_CLOSE. Needs workspace trust off and automatic tasks
# allowed in VS Code's user settings.
# Result: results\close-vscode-<mode>-<run>.jsonl. Creates and removes
# C:\c2webvsc.
param(
  [int]$Runs = 2,
  [string[]]$Modes = @('return', 'exit', 'linger'),
  [int]$Views = 16,
  [int]$Chain = 2,
  [int]$Port = 47550,
  [string]$Code = 'C:\Program Files\Microsoft VS Code\Code.exe'
)
. (Join-Path $PSScriptRoot 'lib.ps1')
$n = 0
foreach ($mode in $Modes) {
  for ($r = 0; $r -lt $Runs; $r++) {
    $name = "c2webvsc-$mode-$r"
    $dir = "C:\c2webvsc\$name"; New-Item -ItemType Directory -Force "$dir\.vscode" | Out-Null
    $out = Join-Path $ProbeResults "close-vscode-$mode-$r.jsonl"; Remove-Item $out -ErrorAction SilentlyContinue
    $p = $Port + $n; $n++
    @{ version = '2.0.0'; tasks = @(@{ label = 'views-serve'; type = 'process'; command = $ProbeExe
          args = @('--out', $out, 'views-serve', '--tag', 'vscode', '--chain', "$Chain", '--views', "$Views", '--port', "$p", '--mode', $mode)
          runOptions = @{ runOn = 'folderOpen' } }) } |
      ConvertTo-Json -Depth 6 | Set-Content "$dir\.vscode\tasks.json"
    '{ "workbench.startupEditor": "none" }' | Set-Content "$dir\.vscode\settings.json"
    & $Code -n $dir
    $w = $null
    for ($i = 0; $i -lt 60 -and -not $w; $i++) { Start-Sleep -Milliseconds 500; $w = Get-Windows | ? { $_.Process -eq 'Code' -and $_.Title -like "*$name*" } | Select-Object -First 1 }
    if (-not (Wait-Line $out 'views-listening' 1 30)) { Add-Content $out '{"probe":"script-error","note":"the server never listened"}'; continue }
    Start-Process -FilePath $ProbeExe -WindowStyle Hidden -ArgumentList @('--out', $out, 'views-client', '--views', $Views, '--port', $p, '--tag', 'browsers')
    if (-not (Wait-Line $out 'views-ready')) { Add-Content $out '{"probe":"script-error","note":"the views never connected"}' }
    Start-Sleep -Seconds 1
    Add-Content $out ('{"probe":"host-close","host":"vscode","t_ms":' + [DateTimeOffset]::Now.ToUnixTimeMilliseconds() + '}')
    Close-Window $w.Handle
    if ($mode -eq 'linger') { Start-Sleep -Seconds (5 * ($Chain + 2) + 3) } else { Start-Sleep -Seconds 6 }
    Get-Process probe -ErrorAction SilentlyContinue | ? { $_.Path -eq $ProbeExe } | % {
      Add-Content $out ('{"probe":"survivor","survivor_pid":' + $_.Id + '}'); $_ | Stop-Process -Force
    }
  }
}
Remove-Item C:\c2webvsc -Recurse -Force
"cleanup (close-vscode): C:\c2webvsc removed=$(-not (Test-Path C:\c2webvsc))" | Add-Content (Join-Path $ProbeResults 'cleanup.log')
