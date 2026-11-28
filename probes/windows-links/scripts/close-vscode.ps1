# Probe 5 in VS Code's integrated terminal, as #300 ran H2: a folder-open
# task starts the three-process close-watch chain, then the VS Code window is
# sent WM_CLOSE. Needs workspace trust off and automatic tasks allowed in
# VS Code's user settings. Results: results\close-vscode-<run>.jsonl.
# Creates and removes C:\c2vsc.
param([int]$Runs = 3)
$root = Split-Path $PSScriptRoot
. (Join-Path $PSScriptRoot 'fw-lib.ps1')
$exe = Join-Path $root 'target\release\probe.exe'
Add-Type -Namespace W2 -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);'
for ($r = 0; $r -lt $Runs; $r++) {
  $dir = "C:\c2vsc\c2vsc-$r"; New-Item -ItemType Directory -Force "$dir\.vscode" | Out-Null
  $out = Join-Path $root "results\close-vscode-$r.jsonl"; Remove-Item $out -ErrorAction SilentlyContinue
  @{ version = '2.0.0'; tasks = @(@{ label = 'close-watch'; type = 'process'; command = $exe
        args = @('--out', $out, 'close-watch', '--tag', 'vscode', '--chain', '2'); runOptions = @{ runOn = 'folderOpen' } }) } |
    ConvertTo-Json -Depth 6 | Set-Content "$dir\.vscode\tasks.json"
  '{ "workbench.startupEditor": "none" }' | Set-Content "$dir\.vscode\settings.json"
  & 'C:\Program Files\Microsoft VS Code\Code.exe' -n $dir
  $w = $null
  for ($i = 0; $i -lt 60 -and -not $w; $i++) { Start-Sleep -Milliseconds 500; $w = Get-Windows | ? { $_.Process -eq 'Code' -and $_.Title -like "*c2vsc-$r*" } | Select-Object -First 1 }
  # Wait for the chain to start (all three close-start lines).
  for ($i = 0; $i -lt 40; $i++) { if ((Test-Path $out) -and @(Get-Content $out | Select-String 'close-start').Count -ge 3) { break }; Start-Sleep -Milliseconds 500 }
  Start-Sleep -Seconds 1
  Add-Content $out ('{"probe":"host-close","host":"vscode","window":"' + $w.Title + '","t_ms":' + [DateTimeOffset]::Now.ToUnixTimeMilliseconds() + '}')
  [W2.U]::PostMessageW([IntPtr]$w.Handle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  Start-Sleep -Seconds 18
  Get-Process probe -ErrorAction SilentlyContinue | ? { $_.Path -eq $exe } | % { Add-Content $out ('{"probe":"survivor","survivor_pid":' + $_.Id + '}'); $_ | Stop-Process -Force }
}
Remove-Item C:\c2vsc -Recurse -Force
"cleanup (close-vscode): C:\c2vsc removed=$(-not (Test-Path C:\c2vsc))" | Add-Content (Join-Path $root 'results\cleanup.log')
