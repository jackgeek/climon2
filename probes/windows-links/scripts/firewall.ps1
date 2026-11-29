# Probe 1: Windows Defender Firewall and the relay. Run elevated on the VM,
# in the owner's interactive session (the prompt appears on that desktop).
#   -Phase prompts : for each identity and listen address, does a prompt
#                    appear, what does it say, what rules exist before and
#                    after Cancel.
#   -Phase reach   : starts the reachability listeners (47201-47207) and
#                    leaves them up for -HoldMinutes; dial them from another
#                    machine, then run -Phase cleanup.
#   -Phase cleanup : stops the listeners and removes every rule and folder
#                    this probe created, including the "Query User" rules the
#                    prompts left for the earlier probes' C:\c2probe-out\probe.exe.
# Each listener is a copy of probe.exe named climon2-relay.exe in a folder of
# its own, as each relay version has its own path.
param([ValidateSet('prompts', 'reach', 'cleanup')][string]$Phase, [int]$HoldMinutes = 30)
$root = Split-Path $PSScriptRoot
. (Join-Path $PSScriptRoot 'fw-lib.ps1')
$src = Join-Path $root 'target\release\probe.exe'
$base = 'C:\c2fw'
$out = Join-Path $root "results\firewall-$Phase.jsonl"
$log = Join-Path $root 'results\cleanup.log'
function Rec($o) { $o | ConvertTo-Json -Compress -Depth 6 | Add-Content $out }

function New-Relay([string]$name) {
  $d = Join-Path $base "versions\$name"; New-Item -ItemType Directory -Force $d | Out-Null
  $p = Join-Path $d 'climon2-relay.exe'; Copy-Item $src $p -Force; $p
}

function Start-Listener([string]$exe, [string]$identity, [string]$addr, [int]$port, [int]$holdMs, $cred) {
  $a = @('--out', "$base\listen.jsonl", 'bind', '--addr', $addr, '--port', $port, '--listen', '--hold', $holdMs, '--tag', "${identity}:${addr}:$port")
  switch ($identity) {
    'admin-elevated' { Start-Process $exe -ArgumentList $a -WindowStyle Hidden }
    'admin-filtered' { & runas.exe /trustlevel:0x20000 ("`"$exe`" " + ($a | % { "`"$_`"" }) -join ' ') }
    'standard' { Start-Process $exe -ArgumentList $a -Credential $cred -WorkingDirectory $base -WindowStyle Hidden }
  }
}

function Find-Prompt($before, [int]$waitMs = 6000) {
  $end = (Get-Date).AddMilliseconds($waitMs)
  do {
    $new = @(Get-NewWindows $before | ? { $_.Title -or $_.Class -match 'Dialog|#32770' })
    if ($new) { Start-Sleep -Milliseconds 800; return @(Get-NewWindows $before | ? { $_.Title -or $_.Class -match 'Dialog|#32770' }) }
    Start-Sleep -Milliseconds 250
  } while ((Get-Date) -lt $end)
  @()
}

if ($Phase -eq 'prompts') {
  Remove-Item $out -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force $base | Out-Null
  icacls $base /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
  $pw = -join ((48..57 + 65..90 + 97..122) | Get-Random -Count 20 | % { [char]$_ }) + '!a1'
  $sec = ConvertTo-SecureString $pw -AsPlainText -Force
  New-LocalUser -Name c2probe -Password $sec -AccountNeverExpires -PasswordNeverExpires | Out-Null
  Add-LocalGroupMember -Group Users -Member c2probe
  $cred = New-Object System.Management.Automation.PSCredential('c2probe', $sec)
  try {
    $port = 47300
    foreach ($identity in 'admin-elevated', 'admin-filtered', 'standard') {
      foreach ($addr in '127.0.0.1', '172.30.0.2', '0.0.0.0') {
        $port++
        $exe = New-Relay "$identity-$($addr.Replace('.', '_'))"
        $before = Get-Windows
        Start-Listener $exe $identity $addr $port 25000 $cred
        $prompt = Find-Prompt $before
        $text = @($prompt | % { Get-WindowText $_.Handle })
        $rulesShown = @(Get-ProgramRules $exe)
        $cancelled = $false
        foreach ($w in $prompt) { if (Invoke-Button $w.Handle 'Cancel') { $cancelled = $true } }
        Start-Sleep -Seconds 2
        Rec ([ordered]@{ probe = 'fw-prompt'; identity = $identity; addr = $addr; port = $port; exe = $exe
            windows = @($prompt | select Class, Title, Process); text = $text
            rules_while_shown = $rulesShown; cancel_pressed = $cancelled; rules_after_cancel = @(Get-ProgramRules $exe)
            still_open = @(Get-NewWindows $before | ? { $_.Title } | select Class, Title, Process) })
        Get-Process climon2-relay -ErrorAction SilentlyContinue | Stop-Process -Force
        Start-Sleep -Seconds 1
      }
    }
    # The upgrade: a new version folder after the first was cancelled.
    $before = Get-Windows
    $exe = New-Relay 'upgrade-0.2.0'
    Start-Listener $exe 'admin-elevated' '0.0.0.0' 47399 25000 $null
    $prompt = Find-Prompt $before
    Rec ([ordered]@{ probe = 'fw-prompt-upgrade'; exe = $exe; windows = @($prompt | select Class, Title, Process); text = @($prompt | % { Get-WindowText $_.Handle }) })
    foreach ($w in $prompt) { Invoke-Button $w.Handle 'Cancel' | Out-Null }
    Start-Sleep -Seconds 2
    Rec ([ordered]@{ probe = 'fw-prompt-upgrade-rules'; rules = @(Get-ProgramRules $exe) })
    # With a port rule covering the port, does a new path still prompt?
    New-NetFirewallRule -Name 'c2probe-port-47398' -DisplayName 'c2probe-port-47398' -Direction Inbound -Protocol TCP -LocalPort 47398 -Action Allow -Profile Any | Out-Null
    $before = Get-Windows
    $exe = New-Relay 'portrule-0.3.0'
    Start-Listener $exe 'admin-elevated' '0.0.0.0' 47398 25000 $null
    $prompt = Find-Prompt $before
    Rec ([ordered]@{ probe = 'fw-prompt-with-port-rule'; exe = $exe; windows = @($prompt | select Class, Title, Process); text = @($prompt | % { Get-WindowText $_.Handle }) })
    foreach ($w in $prompt) { Invoke-Button $w.Handle 'Cancel' | Out-Null }
    Get-Process climon2-relay -ErrorAction SilentlyContinue | Stop-Process -Force
  }
  finally {
    Get-Process climon2-relay -ErrorAction SilentlyContinue | Stop-Process -Force
    Remove-LocalUser -Name c2probe -ErrorAction SilentlyContinue
    Get-CimInstance Win32_UserProfile | ? { $_.LocalPath -like '*\c2probe*' } | Remove-CimInstance
    "cleanup (firewall prompts): c2probe removed=$(-not (Get-LocalUser c2probe -ErrorAction SilentlyContinue))" | Add-Content $log
  }
}

if ($Phase -eq 'reach') {
  Remove-Item $out -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force $base | Out-Null
  $hold = $HoldMinutes * 60000
  function Port-Rule([int]$p) { New-NetFirewallRule -Name "c2probe-port-$p" -DisplayName "c2probe-port-$p" -Direction Inbound -Protocol TCP -LocalPort $p -Action Allow -Profile Private | Out-Null }
  function Start-Cancelled([string]$name, [int]$p) {
    $before = Get-Windows; $exe = New-Relay $name
    Start-Listener $exe 'admin-elevated' '0.0.0.0' $p $hold $null
    $prompt = Find-Prompt $before
    $c = $false; foreach ($w in $prompt) { if (Invoke-Button $w.Handle 'Cancel') { $c = $true } }
    Start-Sleep -Seconds 2
    Rec ([ordered]@{ probe = 'fw-reach-setup'; port = $p; exe = $exe; prompt = @($prompt | select Title, Process); cancel_pressed = $c; rules = @(Get-ProgramRules $exe) })
  }
  # 47207: prompt cancelled, nothing else (the baseline block).
  Start-Cancelled 'r7-cancelled' 47207
  # 47203: prompt cancelled, then the port rule added.
  Start-Cancelled 'r3-cancelled-then-port-rule' 47203; Port-Rule 47203
  # 47202: port rule first, then a version that never had a rule.
  Port-Rule 47202; $e = New-Relay 'r2-port-rule-only'; $before = Get-Windows
  Start-Listener $e 'admin-elevated' '0.0.0.0' 47202 $hold $null
  Rec ([ordered]@{ probe = 'fw-reach-setup'; port = 47202; exe = $e; prompt = @(Find-Prompt $before | select Title, Process); rules = @(Get-ProgramRules $e) })
  # 47201: no rule; the prompt is left unanswered.
  $e = New-Relay 'r1-no-rule'; $before = Get-Windows
  Start-Listener $e 'admin-elevated' '0.0.0.0' 47201 $hold $null
  Rec ([ordered]@{ probe = 'fw-reach-setup'; port = 47201; exe = $e; prompt = @(Find-Prompt $before | select Title, Process); note = 'prompt left open' })
  # 47204: a per-program allow rule for this version's path (what "Allow" would add).
  $e4 = New-Relay 'r4-0.1.0'
  New-NetFirewallRule -Name 'c2probe-program-r4' -DisplayName 'c2probe-program-r4' -Direction Inbound -Program $e4 -Action Allow -Profile Private | Out-Null
  Start-Listener $e4 'admin-elevated' '0.0.0.0' 47204 $hold $null
  # 47205: the upgrade. The next version's path, with only r4's program rule.
  $e5 = New-Relay 'r5-0.2.0'; $before = Get-Windows
  Start-Listener $e5 'admin-elevated' '0.0.0.0' 47205 $hold $null
  $pr = Find-Prompt $before; foreach ($w in $pr) { Invoke-Button $w.Handle 'Cancel' | Out-Null }
  Rec ([ordered]@{ probe = 'fw-reach-setup'; port = 47205; exe = $e5; prompt = @($pr | select Title, Process); note = 'prompt cancelled'; rules = @(Get-ProgramRules $e5) })
  # 47206: listening on the LAN address, with the port rule.
  Port-Rule 47206; $e = New-Relay 'r6-lan-addr'
  Start-Listener $e 'admin-elevated' '172.30.0.2' 47206 $hold $null
  Start-Sleep -Seconds 2
  Rec ([ordered]@{ probe = 'fw-reach-ready'; listeners = @(Get-NetTCPConnection -State Listen -LocalPort (47201..47207) -ErrorAction SilentlyContinue | select LocalAddress, LocalPort, OwningProcess)
      profile = (Get-NetConnectionProfile | select InterfaceAlias, NetworkCategory) })
}

if ($Phase -eq 'cleanup') {
  Get-Process climon2-relay -ErrorAction SilentlyContinue | Stop-Process -Force
  $removed = @()
  Get-NetFirewallApplicationFilter | ? { $_.Program -like "$base\*" -or $_.Program -like 'C:\c2probe-out\*' } | % { $r = $_ | Get-NetFirewallRule; $removed += "$($r.DisplayName) [$($r.Action)] $($_.Program)"; $r | Remove-NetFirewallRule }
  Get-NetFirewallRule -Name 'c2probe-*' -ErrorAction SilentlyContinue | % { $removed += "$($_.DisplayName) [$($_.Action)]"; $_ | Remove-NetFirewallRule }
  if (Test-Path "$base\listen.jsonl") { Copy-Item "$base\listen.jsonl" (Join-Path $root 'results\firewall-listeners.jsonl') -Force }
  Remove-Item $base -Recurse -Force -ErrorAction SilentlyContinue
  $left = @(Get-NetFirewallApplicationFilter | ? { $_.Program -like "$base\*" -or $_.Program -like 'C:\c2probe-out\*' }).Count + @(Get-NetFirewallRule -Name 'c2probe-*' -ErrorAction SilentlyContinue).Count
  "cleanup (firewall): removed $($removed.Count) rules: $($removed -join '; '); rules left=$left; $base removed=$(-not (Test-Path $base))" | Add-Content $log
}
