# Probe 2: who can bind the relay's port. Run elevated on the VM.
# Creates the temporary standard account c2probe and C:\c2probe-out, and
# removes both at the end. Results: results\exclusive.jsonl.
param([int]$Port = 47110)
$ErrorActionPreference = 'Stop'
$Lan = (Get-NetIPAddress -AddressFamily IPv4 | ? { $_.IPAddress -ne '127.0.0.1' -and $_.PrefixOrigin -ne 'WellKnown' } | Select-Object -First 1).IPAddress
$root = Split-Path $PSScriptRoot
$exeSrc = Join-Path $root 'target\release\probe.exe'
$work = 'C:\c2probe-out'
$out = Join-Path $root 'results\exclusive.jsonl'
Remove-Item $out -ErrorAction SilentlyContinue

New-Item -ItemType Directory -Force $work | Out-Null
icacls $work /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null   # BUILTIN\Users modify
Copy-Item $exeSrc "$work\probe.exe" -Force
$exe = "$work\probe.exe"
$pw = -join ((48..57 + 65..90 + 97..122) | Get-Random -Count 20 | % { [char]$_ }) + '!a1'
$sec = ConvertTo-SecureString $pw -AsPlainText -Force
New-LocalUser -Name c2probe -Password $sec -AccountNeverExpires -PasswordNeverExpires | Out-Null
Add-LocalGroupMember -Group Users -Member c2probe
$cred = New-Object System.Management.Automation.PSCredential('c2probe', $sec)

function Probe-Other([string[]]$a) {
  $tmp = "$work\other.jsonl"; Remove-Item $tmp -ErrorAction SilentlyContinue
  Start-Process -FilePath $exe -ArgumentList (@('--out', $tmp) + $a) -Credential $cred `
    -WorkingDirectory $work -WindowStyle Hidden -Wait -LoadUserProfile:$false
  if (Test-Path $tmp) { Get-Content $tmp | Add-Content $out } else { Add-Content $out ('{"probe":"other-missing","args":"' + ($a -join ' ') + '"}') }
}

try {
  $firsts = @(
    @{ addr = '127.0.0.1'; opts = @() }, @{ addr = '127.0.0.1'; opts = @('--excl') },
    @{ addr = $Lan; opts = @() }, @{ addr = $Lan; opts = @('--excl') },
    @{ addr = '0.0.0.0'; opts = @() }, @{ addr = '0.0.0.0'; opts = @('--excl') }
  )
  $i = 0
  foreach ($f in $firsts) {
    $p = $Port + $i; $i++
    $seconds = if ($f.addr -eq '0.0.0.0') { @('0.0.0.0', '127.0.0.1', $Lan) } else { @($f.addr, '0.0.0.0') }
    foreach ($user in 'same', 'other') {
      foreach ($a2 in $seconds) {
        foreach ($o2 in @(@(), @('--reuse'), @('--excl'))) {
          $ftag = "first:$($f.addr):$($f.opts -join '')"
          $stag = "second:${user}:$($a2):$($o2 -join '')"
          $first = Start-Process -FilePath $exe -PassThru -WindowStyle Hidden -ArgumentList (@('--out', $out, 'bind', '--addr', $f.addr, '--port', $p, '--listen', '--hold', '9000', '--tag', $ftag) + $f.opts)
          Start-Sleep -Milliseconds 700
          $sargs = @('bind', '--addr', $a2, '--port', $p, '--listen', '--hold', '4000', '--tag', $stag) + $o2
          if ($user -eq 'same') {
            $s = Start-Process -FilePath $exe -PassThru -WindowStyle Hidden -ArgumentList (@('--out', $out) + $sargs)
            Start-Sleep -Milliseconds 500
          } else {
            # The second account's bind runs to completion (2.5 s hold) while we dial below in parallel.
            $job = Start-Job -ScriptBlock ${function:Probe-Other} -ArgumentList (,$sargs) -InitializationScript ([scriptblock]::Create("`$exe='$exe';`$work='$work';`$out='$out';`$cred=[pscredential]::new('c2probe',(ConvertTo-SecureString '$pw' -AsPlainText -Force))"))
            Start-Sleep -Milliseconds 3500
          }
          # Who answers a dial to the first socket's address now?
          $dial = if ($f.addr -eq '0.0.0.0') { $a2 } else { $f.addr }
          & $exe --out $out connect --addr $dial --port $p --tag "dial:${stag}:$dial"
          if ($user -eq 'same') { $s.WaitForExit() } else { $job | Wait-Job | Receive-Job; Remove-Job $job }
          $first.WaitForExit()
          Add-Content $out '{"probe":"case-end"}'
        }
      }
    }
  }
}
finally {
  Remove-LocalUser -Name c2probe -ErrorAction SilentlyContinue
  $prof = Get-CimInstance Win32_UserProfile | ? { $_.LocalPath -like '*\c2probe*' }
  if ($prof) { $prof | Remove-CimInstance }
  Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
  "cleanup: c2probe removed=$(-not (Get-LocalUser c2probe -ErrorAction SilentlyContinue)); $work removed=$(-not (Test-Path $work))" | Add-Content (Join-Path $root 'results\cleanup.log')
}
