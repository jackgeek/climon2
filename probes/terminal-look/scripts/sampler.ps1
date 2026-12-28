# The probe's helper outside the terminal, started hidden by look.ps1. It
# answers each step the probe marks ready in probe.jsonl, then writes
# <step>.done so the probe goes on. Records go to sampler.jsonl.
param([string]$Dir, [long]$Window, [switch]$ByHand, [switch]$Automatic)
. (Join-Path $PSScriptRoot 'lib.ps1')
$probeOut = Join-Path $Dir 'probe.jsonl'
$log = Join-Path $Dir 'sampler.jsonl'
$sentinel = 'c2probe-clipboard-sentinel'

function Done([string]$step) { New-Item -ItemType File -Force (Join-Path $Dir "$step.done") | Out-Null }

function Picture([string]$name) {
  $png = Join-Path $Dir "$name.png"
  $rect = Save-WindowPicture $Window $png
  @{ png = $png; rect = $rect }
}

function Title-Sample([string]$step) {
  $p = Picture $step
  $title = [Look]::Title([IntPtr]$Window)
  Add-Record $log @{ sampled = $step; window_title = $title; code_points = (Get-CodePoints $title); names = (Get-TitleNames $Window) }
}

function Set-Gesture([string]$name) {
  $tmp = Join-Path $Dir 'gesture.tmp'
  Set-Content -NoNewline -Path $tmp -Value $name
  Move-Item -Force $tmp (Join-Path $Dir 'gesture')
}

function Clip { try { Get-Clipboard -Raw } catch { "<error $_>" } }

# Each gesture in the magenta box the probe drew, found in a picture.
function Mouse-Automatic {
  Set-Clipboard -Value $sentinel
  $p = Picture 'mouse-before'
  $found = & $ProbeExe find --png $p.png --rgb ff00ff | ConvertFrom-Json
  if (-not $found) { Add-Record $log @{ sampled = 'mouse'; error = 'target box not found in the picture' }; return }
  $r = $p.rect; $b = $found.bbox
  $x0 = $r.Left + $b[0]; $y0 = $r.Top + $b[1]; $x1 = $r.Left + $b[2]; $y1 = $r.Top + $b[3]
  $w = $x1 - $x0; $h = $y1 - $y0
  $cx = [int](($x0 + $x1) / 2); $cy = [int](($y0 + $y1) / 2)
  $wordsY = [int]($y0 + $h * 2.5 / 6); $wordsX0 = [int]($x0 + $w * 2.5 / 40); $wordsX1 = [int]($x0 + $w * 27.5 / 40)
  Add-Record $log @{ sampled = 'mouse-target'; bbox_screen = @($x0, $y0, $x1, $y1) }

  $click = { param($x, $y, $button) [Look]::Move($x, $y); Start-Sleep -Milliseconds 80; [Look]::Down($button); Start-Sleep -Milliseconds 80; [Look]::Up($button) }
  $drag = { param($xa, $xb, $y) [Look]::Move($xa, $y); Start-Sleep -Milliseconds 80; [Look]::Down(0)
    foreach ($i in 1..10) { [Look]::Move([int]($xa + ($xb - $xa) * $i / 10), $y); Start-Sleep -Milliseconds 40 }
    [Look]::Up(0) }
  $with = { param([byte]$vk, $action) [Look]::KeyDown($vk); Start-Sleep -Milliseconds 60; & $action; Start-Sleep -Milliseconds 60; [Look]::KeyUp($vk) }
  $gestures = [ordered]@{
    'click'       = { & $click $cx $cy 0 }
    'alt-click'   = { & $with $VK.Alt { & $click $cx $cy 0 } }
    'shift-click' = { & $with $VK.Shift { & $click $cx $cy 0 } }
    'alt-drag'    = { & $with $VK.Alt { & $drag ($x0 + 10) ($x1 - 10) $cy } }
    'right-click' = { & $click $cx $cy 1 }
    'shift-drag'  = { & $with $VK.Shift { & $drag $wordsX0 $wordsX1 $wordsY } }
    'copy'        = { & $with $VK.Ctrl { [Look]::KeyDown($VK.C); Start-Sleep -Milliseconds 60; [Look]::KeyUp($VK.C) } }
  }
  foreach ($g in $gestures.Keys) {
    [Look]::SetForegroundWindow([IntPtr]$Window) | Out-Null
    Set-Gesture $g; Start-Sleep -Milliseconds 300
    & $gestures[$g]
    Start-Sleep -Milliseconds 700
    $after = Picture "mouse-$g"
    $clip = "$(Clip)"
    Add-Record $log @{ sampled = "mouse-$g"; clipboard_is_sentinel = ($clip -eq $sentinel); clipboard_head = $clip.Substring(0, [math]::Min(60, $clip.Length)) }
    if ($g -eq 'right-click' -or $g -eq 'alt-click') {
      # Close a menu the host may have opened; the Escape is tagged so.
      Set-Gesture "$g-escape"; [Look]::KeyDown($VK.Escape); [Look]::KeyUp($VK.Escape); Start-Sleep -Milliseconds 300
    }
  }
  Set-Gesture 'after'
}

# Right-clicks in the magenta box of the paste step, with the step's text
# already on the clipboard, and shows what the window looked like after.
function Paste-Automatic([string]$step) {
  $p = Picture "$step-before"
  $found = & $ProbeExe find --png $p.png --rgb ff00ff | ConvertFrom-Json
  if (-not $found) { Add-Record $log @{ sampled = $step; error = 'target box not found in the picture' }; return }
  $r = $p.rect; $b = $found.bbox
  $cx = [int]($r.Left + ($b[0] + $b[2]) / 2); $cy = [int]($r.Top + ($b[1] + $b[3]) / 2)
  [Look]::SetForegroundWindow([IntPtr]$Window) | Out-Null
  Set-Gesture $step; Start-Sleep -Milliseconds 300
  [Look]::Move($cx, $cy); Start-Sleep -Milliseconds 80; [Look]::Down(1); Start-Sleep -Milliseconds 80; [Look]::Up(1)
  Start-Sleep -Milliseconds 1500
  Picture "$step-after" | Out-Null
  Add-Record $log @{ sampled = $step; clicked_screen = @($cx, $cy); clipboard_after = "$(Clip)" }
  # Close a menu or a question the host may have opened; the Escape is tagged so.
  Set-Gesture "$step-escape"; [Look]::KeyDown($VK.Escape); [Look]::KeyUp($VK.Escape); Start-Sleep -Milliseconds 500
  Set-Gesture 'after'
}

$handled = @{}
for ($n = 0; $n -lt 3000; $n++) {
  if (Test-Path $probeOut) {
    foreach ($line in @(Get-Content -Encoding utf8 $probeOut)) {
      $rec = $line | ConvertFrom-Json
      if ($rec.probe -eq 'end' -and -not $handled['end']) {
        $handled['end'] = 1
        Start-Sleep -Milliseconds 1500
        Title-Sample 'title-after-exit'
        Add-Record $log @{ sampler = 'end' }
        exit 0
      }
      $step = $rec.ready
      if (-not $step -or $handled[$step]) { continue }
      $handled[$step] = 1
      switch -Wildcard ($step) {
        'colours' { $p = Picture $step; & $ProbeExe scan --png $p.png --expect (Join-Path $Dir 'colours.expect.json') --tag $step | Add-Content -Encoding utf8 $log; break }
        'glyphs' { $p = Picture $step; & $ProbeExe scan --png $p.png --expect (Join-Path $Dir 'glyphs.expect.json') --tag $step | Add-Content -Encoding utf8 $log; break }
        'title-*' { Title-Sample $step; break }
        'mouse' { Mouse-Automatic; break }
        'paste-*-set' { Set-Clipboard -Value $rec.clipboard; Add-Record $log @{ sampled = $step; clipboard_set = "$(Clip)" }; break }
        'paste-*' { Paste-Automatic $step; break }
        'mouse-copied' { Add-Record $log @{ sampled = $step; clipboard = (Clip) }; break }
        'clipboard-*-before' { Set-Clipboard -Value $sentinel; break }
        'clipboard-*' {
          Start-Sleep -Milliseconds 500
          $size = [int]$step.Substring(10)
          $got = Clip; $want = (& $ProbeExe payload --size $size) -join ''
          Add-Record $log @{ sampled = $step; size = $size; clipboard_chars = "$got".Length; equals_payload = ($got -ceq $want); is_sentinel = ($got -eq $sentinel) }
          break
        }
      }
      Done $step
    }
  }
  Start-Sleep -Milliseconds 100
}
Add-Record $log @{ sampler = 'gave up after five minutes' }
