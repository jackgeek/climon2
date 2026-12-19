# Probe 4: a process's creation time, read by itself and by other
# processes, and what Windows gives a process number's next holder. Run
# elevated. Creates the temporary standard account c2probe and
# C:\c2webprobe, and removes both at the end.
# Result: results\identity.jsonl.
param([int]$Reuses = 20)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lib.ps1')
$work = 'C:\c2webprobe'
$out = Join-Path $ProbeResults 'identity.jsonl'
Remove-Item $out -ErrorAction SilentlyContinue
$cred = New-ProbeAccount $work
try {
  # One process, asked about by the same account, by the same account with a
  # filtered token, and by the second account; then again once it has ended.
  $target = Start-Process -FilePath $ProbeExe -PassThru -WindowStyle Hidden -ArgumentList @('--out', $out, 'id-self', '--hold', '12000', '--tag', 'target')
  Start-Sleep -Seconds 1
  & $ProbeExe --out $out id-of --target $target.Id --tag same-account
  & runas.exe /trustlevel:0x20000 "`"$ProbeExe`" --out `"$out`" id-of --target $($target.Id) --tag filtered-token"
  Start-AsProbeAccount $work $cred @('id-of', '--target', $target.Id, '--tag', 'second-account')
  Start-Sleep -Seconds 4
  Add-OtherLines $work $out 'second-account'
  $target.WaitForExit()
  $id = $target.Id
  # While this script still holds the ended process open, and after it lets go.
  & $ProbeExe --out $out id-of --target $id --tag ended-and-still-held-open
  $target.Dispose()
  & $ProbeExe --out $out id-of --target $id --tag ended-and-released
  # Process numbers coming round again.
  & $ProbeExe --out $out id-reuse --reuses $Reuses
}
finally {
  Remove-ProbeAccount $work 'identity'
}
