# Runs every look probe in the terminal this script is started in. Type it
# into a Windows Terminal tab or an ordinary VS Code integrated terminal
# (not a task terminal), with that window in front and nothing over it:
#
#   pwsh -NoProfile -File <repo>\probes\terminal-look\scripts\look.ps1 -HostName wt
#
# A hidden helper (sampler.ps1) takes pictures of the window, reads its
# title and the clipboard, and clicks and drags in the window for the mouse
# step. Keep hands off the mouse and keyboard until it says it is done,
# about two minutes. With -ByHand the probe asks you to make each mouse
# gesture yourself and press Enter; use it if synthetic input does not reach
# the host.
#
# Result: results\<host>-<time>\probe.jsonl (what the host sent back),
# sampler.jsonl (what was seen outside it) and the pictures. It changes
# nothing on the machine but the clipboard.
param(
  [Parameter(Mandatory)][ValidateSet('wt', 'vscode', 'other')][string]$HostName,
  [switch]$ByHand,
  [string[]]$Steps = @('env', 'queries', 'colours', 'glyphs', 'title', 'mouse', 'paste', 'clipboard')
)
. (Join-Path $PSScriptRoot 'lib.ps1')
if (-not (Test-Path $ProbeExe)) { throw "build the probe first: cargo build --release --locked in $ProbeRoot" }
$hostWindow = [Look]::GetForegroundWindow()
$dir = Join-Path $ProbeResults ("$HostName-" + (Get-Date).ToString('yyyyMMdd-HHmmss'))
New-Item -ItemType Directory -Force $dir | Out-Null
$probeOut = Join-Path $dir 'probe.jsonl'
Add-Record (Join-Path $dir 'sampler.jsonl') @{ sampler = 'start'; host = $HostName; window = [long]$hostWindow; title = [Look]::Title($hostWindow); by_hand = [bool]$ByHand }

$sampler = Start-Process pwsh -WindowStyle Hidden -PassThru -ArgumentList @(
  '-NoProfile', '-File', (Join-Path $PSScriptRoot 'sampler.ps1'),
  '-Dir', $dir, '-Window', [long]$hostWindow, $(if ($ByHand) { '-ByHand' } else { '-Automatic' }))
$probeArgs = @('--out', $probeOut, '--sync', $dir, '--wait', '60000') + $(if ($ByHand) { @('--by-hand') } else { @() }) + $Steps
& $ProbeExe @probeArgs
$sampler.WaitForExit(30000) | Out-Null
"done: $dir"
