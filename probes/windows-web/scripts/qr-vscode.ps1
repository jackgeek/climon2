# Probe 5 in VS Code's integrated terminal: a folder-open task draws the
# code in the panel, which the workspace's settings open at full size. Needs
# workspace trust off and automatic tasks allowed in VS Code's user settings.
# Result: lines added to results\qr.jsonl, and results\qr-vscode-<variant>.png.
# Creates and removes C:\c2webvsc.
param(
  [string[]]$Variants = @('half', 'half-swapped', 'sgr', 'cells'),
  [string]$Code = 'C:\Program Files\Microsoft VS Code\Code.exe'
)
. (Join-Path $PSScriptRoot 'lib.ps1')
$out = Join-Path $ProbeResults 'qr.jsonl'
foreach ($v in $Variants) {
  $name = "qr-vscode-$v"
  $dir = "C:\c2webvsc\$name"; New-Item -ItemType Directory -Force "$dir\.vscode" | Out-Null
  @{ version = '2.0.0'; tasks = @(@{ label = 'qr'; type = 'process'; command = $ProbeExe
        args = @('--out', $out, 'qr', '--variant', $v, '--hold', '12000')
        presentation = @{ reveal = 'always'; focus = $true; panel = 'dedicated' }
        runOptions = @{ runOn = 'folderOpen' } }) } |
    ConvertTo-Json -Depth 6 | Set-Content "$dir\.vscode\tasks.json"
  '{ "workbench.startupEditor": "none", "workbench.panel.opensMaximized": "always" }' | Set-Content "$dir\.vscode\settings.json"
  $before = @(Get-Content $out -ErrorAction SilentlyContinue | Select-String -SimpleMatch 'qr-drawn').Count
  & $Code -n $dir
  $w = $null
  for ($i = 0; $i -lt 60 -and -not $w; $i++) { Start-Sleep -Milliseconds 500; $w = Get-Windows | ? { $_.Process -eq 'Code' -and $_.Title -like "*$name*" } | Select-Object -First 1 }
  Wait-Line $out 'qr-drawn' ($before + 1) 30 | Out-Null
  Start-Sleep -Milliseconds 1500
  $png = Join-Path $ProbeResults "$name.png"
  Save-WindowPicture $w.Handle $png
  & $ProbeExe --out $out qr-decode --png $png --tag $name
  Start-Sleep -Seconds 11
  Close-Window $w.Handle
  Start-Sleep -Seconds 3
}
Remove-Item C:\c2webvsc -Recurse -Force
"cleanup (qr-vscode): C:\c2webvsc removed=$(-not (Test-Path C:\c2webvsc))" | Add-Content (Join-Path $ProbeResults 'cleanup.log')
