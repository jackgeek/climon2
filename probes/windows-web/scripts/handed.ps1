# Probe 1, the hand-over: the web monitor's two listeners once a new process
# holds them as copies made with DuplicateHandle, as an upgrade restart hands
# them on (ADR 0013, ADR 0025). Run elevated. Creates the temporary standard
# account c2probe and C:\c2webprobe, and removes both at the end.
# Result: results\handed.jsonl.
#
# `bind-pair` with SO_EXCLUSIVEADDRUSE stands for the old web monitor and
# `take-pair` for the new one. Then a second socket tries each address and
# option, from the same account and from the second one, and three dials show
# who answers. The old process is in one of three states:
#   waits  its handles were closed by the copy, and it is still running, as
#          an old web monitor waits for the new one;
#   ended  the same, and it has ended;
#   keeps  its handles were left open, as when closing them fails.
# Last, the second account asks for the listeners of a web monitor of the
# first, which runs once elevated and once with a filtered token.
param([int]$Port = 47700, [string[]]$States = @('waits', 'ended', 'keeps'))
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lib.ps1')
$work = 'C:\c2webprobe'
$out = Join-Path $ProbeResults 'handed.jsonl'
Remove-Item $out -ErrorAction SilentlyContinue
$cred = New-ProbeAccount $work

$others = @(
  @{ name = '127.0.0.1'; args = @('--addr', '127.0.0.1') },
  @{ name = '::1'; args = @('--addr', '::1') },
  @{ name = '0.0.0.0'; args = @('--addr', '0.0.0.0') },
  @{ name = '::'; args = @('--addr', '::') },
  @{ name = '::dual'; args = @('--addr', '::', '--dual') }
)

function Name-Opts([string[]]$o) { if ($o) { ($o -join '').Replace('--', '') } else { 'plain' } }

# The first line of $out with this probe name and tag, waiting up to $seconds.
function Wait-Record([string]$probe, [string]$tag, [int]$seconds = 20) {
  for ($i = 0; $i -lt $seconds * 10; $i++) {
    if (Test-Path $out) {
      $r = Get-Content $out | % { $_ | ConvertFrom-Json } | ? { $_.probe -eq $probe -and $_.tag -eq $tag } | Select-Object -First 1
      if ($r) { return $r }
    }
    Start-Sleep -Milliseconds 100
  }
  $null
}

function Dial([int]$p, [string]$tag) {
  & $ProbeExe --out $out connect --port $p --addr 127.0.0.1 --tag "dial:127.0.0.1:$tag"
  & $ProbeExe --out $out connect --port $p --addr ::1 --tag "dial:::1:$tag"
  & $ProbeExe --out $out connect --port $p --host localhost --tag "dial:localhost:$tag"
}

try {
  $n = 0
  foreach ($state in $States) {
    $p = $Port + $n; $n++
    $old = Start-Process -FilePath $ProbeExe -PassThru -WindowStyle Hidden -ArgumentList @('--out', $out, 'bind-pair', '--port', $p, '--excl', '--hold', '900000', '--tag', "old:$state")
    $pair = Wait-Record 'bind-pair' "old:$state"
    if (-not $pair -or -not $pair.started) { Add-Content $out ('{"probe":"script-error","note":"the old pair never started","state":"' + $state + '"}'); continue }
    $take = @('--out', $out, 'take-pair', '--from', $old.Id, '--handles', ($pair.handles -join ','), '--hold', '900000', '--tag', "new:$state")
    if ($state -eq 'keeps') { $take += '--keep-source' }
    $new = Start-Process -FilePath $ProbeExe -PassThru -WindowStyle Hidden -ArgumentList $take
    $taken = Wait-Record 'take-pair' "new:$state"
    if (-not $taken -or -not $taken.started) { Add-Content $out ('{"probe":"script-error","note":"the new process did not take the pair","state":"' + $state + '"}'); $old, $new | Stop-Process -Force -ErrorAction SilentlyContinue; continue }
    if ($state -eq 'ended') { $old | Stop-Process -Force; $old.WaitForExit() }
    Add-Content $out ('{"probe":"handed","state":"' + $state + '","old_pid":' + $old.Id + ',"new_pid":' + $new.Id + ',"old_running":' + "$(-not $old.HasExited)".ToLower() + '}')
    Dial $p "H/old=$state/before"
    foreach ($user in 'same', 'other') {
      foreach ($o in $others) {
        foreach ($opt in @(@(), @('--reuse'), @('--excl'))) {
          $tag = "H/old=$state/second=$user,$($o.name),$(Name-Opts $opt)"
          $a = @('bind', '--port', $p, '--listen', '--hold', '3000', '--tag', "second:$tag") + $o.args + $opt
          if ($user -eq 'same') { Start-Process -FilePath $ProbeExe -WindowStyle Hidden -ArgumentList (@('--out', $out) + $a) }
          else { Start-AsProbeAccount $work $cred $a }
          Start-Sleep -Milliseconds 1200
          Dial $p $tag
          Start-Sleep -Milliseconds 2500
          if ($user -eq 'other') { Add-OtherLines $work $out $tag }
          Add-Content $out ('{"probe":"case-end","tag":"' + $tag + '"}')
        }
      }
    }
    $old, $new | Stop-Process -Force -ErrorAction SilentlyContinue
  }
  foreach ($token in 'elevated', 'filtered') {
    $p = $Port + $n; $n++
    $tag = "old:$token-asked-by-other"
    $a = @('--out', $out, 'bind-pair', '--port', $p, '--excl', '--hold', '30000', '--tag', $tag)
    if ($token -eq 'elevated') { Start-Process -FilePath $ProbeExe -WindowStyle Hidden -ArgumentList $a }
    else { & runas.exe /trustlevel:0x20000 ("`"$ProbeExe`" " + (($a | % { "`"$_`"" }) -join ' ')) }
    $pair = Wait-Record 'bind-pair' $tag
    if (-not $pair -or -not $pair.started) { Add-Content $out ('{"probe":"script-error","note":"the old pair never started","token":"' + $token + '"}'); continue }
    Start-AsProbeAccount $work $cred @('take-pair', '--from', $pair.pid, '--handles', ($pair.handles -join ','), '--hold', '3000', '--tag', "new:other-account/old=$token")
    Start-Sleep -Seconds 3
    Add-OtherLines $work $out "other-account/old=$token"
    Dial $p "H/other-account-asked/old=$token"
    Get-Process probe -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  }
}
finally {
  Get-Process probe -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Remove-ProbeAccount $work 'handed'
}
