# Probe 5: the pairing QR code in conhost and Windows Terminal. Run in the
# interactive session, with the screen unlocked and nothing over the new
# windows. Each host draws the code in each of the four ways, by std's write
# and by raw UTF-8 bytes; the script saves a picture of the window, and
# `qr-decode` says whether the code in the picture reads.
# Result: results\qr.jsonl and results\qr-<host>-<variant>[-raw].png.
# A phone's camera is the last word: scan each window by hand as well and
# note what it read in the research document.
param(
  [string[]]$Hosts = @('conhost', 'wt'),
  [string[]]$Variants = @('half', 'half-swapped', 'sgr', 'cells')
)
. (Join-Path $PSScriptRoot 'lib.ps1')
$out = Join-Path $ProbeResults 'qr.jsonl'
Remove-Item $out -ErrorAction SilentlyContinue
foreach ($h in $Hosts) {
  foreach ($v in $Variants) {
    foreach ($raw in '', '-raw') {
      $name = "qr-$h-$v$raw"
      $title = "c2web$name"
      $draw = "`"$ProbeExe`" --out `"$out`" qr --variant $v --hold 9000" + $(if ($raw) { ' --raw' } else { '' })
      $drawn = @(Get-Content $out -ErrorAction SilentlyContinue | Select-String -SimpleMatch 'qr-drawn').Count
      switch ($h) {
        'conhost' { Start-Process conhost.exe -ArgumentList "cmd /c title $title & mode con: cols=100 lines=50 & $draw"; $class = 'ConsoleWindowClass' }
        'wt' { Start-Process wt.exe -ArgumentList "-w new --size 100,50 --title $title --suppressApplicationTitle $draw"; $class = 'CASCADIA_HOSTING_WINDOW_CLASS' }
      }
      $w = Wait-Window $class $title
      Wait-Line $out 'qr-drawn' ($drawn + 1) | Out-Null
      Start-Sleep -Milliseconds 1500
      $png = Join-Path $ProbeResults "$name.png"
      Save-WindowPicture $w.Handle $png
      & $ProbeExe --out $out qr-decode --png $png --tag $name
      Start-Sleep -Seconds 9
    }
  }
}
