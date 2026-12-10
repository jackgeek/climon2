# Probe 4: LockFileEx release, and a lock handed to a child. Same user only;
# a byte-range lock excludes every process regardless of account.
# Results: results\lock.jsonl. Creates and removes a folder under %TEMP%.
param([int]$Runs = 5)
$root = Split-Path $PSScriptRoot
$exe = Join-Path $root 'target\release\probe.exe'
$out = Join-Path $root 'results\lock.jsonl'
Remove-Item $out -ErrorAction SilentlyContinue
$dir = Join-Path $env:TEMP "c2lock-$PID"; New-Item -ItemType Directory $dir | Out-Null
$lf = Join-Path $dir 'relay.lock'

function Tag($s) { Add-Content $out ('{"probe":"case","case":"' + $s + '"}') }

for ($r = 0; $r -lt $Runs; $r++) {
  # A: release after a normal exit (holder ends by itself after 500 ms).
  Tag "normal-exit-$r"
  $h = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList '--out', $out, 'lock', '--path', $lf, '--hold', '500'
  Start-Sleep -Milliseconds 300
  & $exe --out $out lock-try --path $lf --wait-pid $h.Id

  # B: release after TerminateProcess.
  Tag "terminate-$r"
  $h = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList '--out', $out, 'lock', '--path', $lf, '--end', 'spin'
  Start-Sleep -Milliseconds 300
  & $exe --out $out lock-try --path $lf --kill-pid $h.Id
}

foreach ($relock in $false, $true) {
foreach ($mode in 'wait', 'exit') {
  foreach ($unlock in $false, $true) {
    # C: handed-on lock. Parent locks, starts the child with a one-entry
    # handle list, closes its copy, then waits for the child or exits.
    Tag "handoff-$mode-childunlock=$unlock-childrelock=$relock"
    $a = @('--out', $out, 'lock-handoff', '--path', $lf, '--hold', '3000')
    if ($mode -eq 'wait') { $a += '--wait' }
    if ($unlock) { $a += '--child-unlock' }
    if ($relock) { $a += '--child-relock' }
    $p = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList $a
    Start-Sleep -Milliseconds 800
    & $exe --out $out lock-try --path $lf --tag 'third-process-while-child-holds'
    if ($mode -eq 'exit') { $p.WaitForExit(); & $exe --out $out lock-try --path $lf --tag 'third-process-after-parent-exit' }
    # Find the child and time the release when it ends by itself.
    $child = (Get-Content $out | ConvertFrom-Json | ? { $_.probe -eq 'lock-handoff' } | Select-Object -Last 1).child_pid
    & $exe --out $out lock-try --path $lf --wait-pid $child --timeout 5000
    $p.WaitForExit()
  }
}
}
# C2: the parent keeps its copy open; can the child use or re-take the lock?
Tag 'handoff-wait-parent-keeps-handle-childrelock=True'
$p = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList '--out', $out, 'lock-handoff', '--path', $lf, '--hold', '1500', '--wait', '--keep-parent', '--child-relock'
$p.WaitForExit()

# D: handed-on lock, child killed with TerminateProcess while parent waits.
Tag "handoff-wait-child-terminated"
$p = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList '--out', $out, 'lock-handoff', '--path', $lf, '--hold', '60000', '--wait'
Start-Sleep -Milliseconds 800
$child = (Get-Content $out | ConvertFrom-Json | ? { $_.probe -eq 'lock-handoff' } | Select-Object -Last 1).child_pid
& $exe --out $out lock-try --path $lf --kill-pid $child --timeout 5000
$p.WaitForExit()

# E: the alternative lock, an open with no sharing (share mode 0).
for ($r = 0; $r -lt $Runs; $r++) {
  Tag "share-lock-normal-exit-$r"
  $h = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList '--out', $out, 'slock', '--path', $lf, '--hold', '500'
  Start-Sleep -Milliseconds 300
  & $exe --out $out slock-try --path $lf --wait-pid $h.Id
  Tag "share-lock-terminate-$r"
  $h = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList '--out', $out, 'slock', '--path', $lf, '--end', 'spin'
  Start-Sleep -Milliseconds 300
  & $exe --out $out slock-try --path $lf --kill-pid $h.Id
}
foreach ($mode in 'wait', 'exit') {
  Tag "share-lock-handoff-$mode"
  $a = @('--out', $out, 'slock-handoff', '--path', $lf, '--hold', '3000')
  if ($mode -eq 'wait') { $a += '--wait' }
  $p = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList $a
  Start-Sleep -Milliseconds 800
  & $exe --out $out slock-try --path $lf --tag 'third-process-while-child-holds'
  if ($mode -eq 'exit') { $p.WaitForExit(); & $exe --out $out slock-try --path $lf --tag 'third-process-after-parent-exit' }
  $child = (Get-Content $out | ConvertFrom-Json | ? { $_.probe -eq 'slock-handoff' } | Select-Object -Last 1).child_pid
  & $exe --out $out slock-try --path $lf --wait-pid $child --timeout 5000
  $p.WaitForExit()
}
Tag "share-lock-handoff-child-terminated"
$p = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList '--out', $out, 'slock-handoff', '--path', $lf, '--hold', '60000', '--wait'
Start-Sleep -Milliseconds 800
$child = (Get-Content $out | ConvertFrom-Json | ? { $_.probe -eq 'slock-handoff' } | Select-Object -Last 1).child_pid
& $exe --out $out slock-try --path $lf --kill-pid $child --timeout 5000
$p.WaitForExit()

Remove-Item $dir -Recurse -Force
"cleanup: lock dir $dir removed=$(-not (Test-Path $dir))" | Add-Content (Join-Path $root 'results\cleanup.log')
