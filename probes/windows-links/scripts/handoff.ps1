# Probe 2, second part: a listener handed to a child through a one-entry
# handle list. The parent closes its copy and then waits for the child or
# exits; while the child holds the socket, dials must reach the child and
# every other bind (same user and a second account, specific and wildcard,
# plain, SO_REUSEADDR and SO_EXCLUSIVEADDRUSE) must fail. Run elevated.
# Creates and removes the account c2probe and C:\c2probe-out.
param([int]$Port = 47150)
$ErrorActionPreference = 'Stop'
$Lan = (Get-NetIPAddress -AddressFamily IPv4 | ? { $_.IPAddress -ne '127.0.0.1' -and $_.PrefixOrigin -ne 'WellKnown' } | Select-Object -First 1).IPAddress
$root = Split-Path $PSScriptRoot
$work = 'C:\c2probe-out'
$out = Join-Path $root 'results\handoff.jsonl'
Remove-Item $out -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $work | Out-Null
icacls $work /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
Copy-Item (Join-Path $root 'target\release\probe.exe') "$work\probe.exe" -Force
$exe = "$work\probe.exe"
$pw = -join ((48..57 + 65..90 + 97..122) | Get-Random -Count 20 | % { [char]$_ }) + '!a1'
$sec = ConvertTo-SecureString $pw -AsPlainText -Force
New-LocalUser -Name c2probe -Password $sec -AccountNeverExpires -PasswordNeverExpires | Out-Null
Add-LocalGroupMember -Group Users -Member c2probe
$cred = New-Object System.Management.Automation.PSCredential('c2probe', $sec)

function As-Other([string[]]$a) {
  $tmp = "$work\other.jsonl"; Remove-Item $tmp -ErrorAction SilentlyContinue
  Start-Process -FilePath $exe -ArgumentList (@('--out', $tmp) + $a) -Credential $cred -WorkingDirectory $work -WindowStyle Hidden -Wait
  if (Test-Path $tmp) { Get-Content $tmp | Add-Content $out } else { Add-Content $out '{"probe":"other-missing"}' }
}

try {
  # Identity check: the second account's process really runs as c2probe.
  As-Other @('host')
  $i = 0
  foreach ($addr in '127.0.0.1', '0.0.0.0') {
    foreach ($mode in 'wait', 'exit') {
      $p = $Port + $i; $i++
      Add-Content $out ('{"probe":"case","case":"handoff-' + $addr + '-' + $mode + '"}')
      $a = @('--out', $out, 'sock-handoff', '--addr', $addr, '--port', $p, '--hold', '30000')
      if ($mode -eq 'wait') { $a += '--wait' }
      $parent = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList $a
      Start-Sleep -Milliseconds 800
      if ($mode -eq 'exit') { $parent.WaitForExit() }
      Add-Content $out ('{"probe":"parent-alive","alive":' + ([string](-not $parent.HasExited)).ToLower() + '}')
      $dialAddr = if ($addr -eq '0.0.0.0') { $Lan } else { $addr }
      & $exe --out $out connect --addr $dialAddr --port $p --tag 'dial-after-parent-closed'
      $seconds = if ($addr -eq '0.0.0.0') { '0.0.0.0', '127.0.0.1', $Lan } else { '127.0.0.1', '0.0.0.0' }
      foreach ($a2 in $seconds) {
        foreach ($o2 in @(@(), @('--reuse'), @('--excl'))) {
          $b = @('bind', '--addr', $a2, '--port', $p, '--listen', '--tag', "same:${a2}:$($o2 -join '')") + $o2
          & $exe --out $out @b
          As-Other (@('bind', '--addr', $a2, '--port', $p, '--listen', '--tag', "other:${a2}:$($o2 -join '')") + $o2)
        }
      }
      & $exe --out $out connect --addr $dialAddr --port $p --tag 'dial-after-binds'
      Get-Process -Id ((Get-Content $out | ConvertFrom-Json | ? probe -eq 'sock-handoff' | Select-Object -Last 1).child_pid) -ErrorAction SilentlyContinue | Stop-Process -Force
      if (-not $parent.HasExited) { $parent.WaitForExit() }
    }
  }
}
finally {
  Remove-LocalUser -Name c2probe -ErrorAction SilentlyContinue
  Get-CimInstance Win32_UserProfile | ? { $_.LocalPath -like '*\c2probe*' } | Remove-CimInstance
  Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
  "cleanup (handoff): c2probe removed=$(-not (Get-LocalUser c2probe -ErrorAction SilentlyContinue)); $work removed=$(-not (Test-Path $work))" | Add-Content (Join-Path $root 'results\cleanup.log')
}
