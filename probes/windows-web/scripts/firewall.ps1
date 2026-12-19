# Probe 2: Windows Defender Firewall and a listener on loopback alone. Run
# elevated, in the interactive session (a prompt would appear on its
# desktop). Each listener is a copy of the probe named climon2-web.exe in a
# folder of its own, as each version's web monitor has its own path.
#
# For each identity the copy listens on 127.0.0.1 and ::1. The script records
# every window that appears, the firewall rules for that program before and
# after, and whether a dial to each address arrives. A last listener on
# 0.0.0.0 is the control: #545 measured that it prompts, so if no prompt is
# seen for it either, this script cannot see prompts on this machine.
# Result: results\firewall.jsonl. Creates c2probe and C:\c2webfw and removes
# them, with every rule made for a program under C:\c2webfw.
param([int]$Port = 47600)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lib.ps1')
$base = 'C:\c2webfw'
$out = Join-Path $ProbeResults 'firewall.jsonl'
Remove-Item $out -ErrorAction SilentlyContinue
function Rec($o) { $o | ConvertTo-Json -Compress -Depth 6 | Add-Content $out }

function New-Web([string]$name) {
  $d = Join-Path $base "versions\$name"; New-Item -ItemType Directory -Force $d | Out-Null
  $p = Join-Path $d 'climon2-web.exe'; Copy-Item $ProbeExe $p -Force; $p
}

function Start-Listener([string]$exe, [string]$identity, [string[]]$a, $cred) {
  $a = @('--out', "$base\listen.jsonl") + $a
  switch ($identity) {
    'admin-elevated' { Start-Process $exe -ArgumentList $a -WindowStyle Hidden }
    'admin-filtered' { & runas.exe /trustlevel:0x20000 ("`"$exe`" " + (($a | % { "`"$_`"" }) -join ' ')) }
    'standard' { Start-Process $exe -ArgumentList $a -Credential $cred -WorkingDirectory $base -WindowStyle Hidden -LoadUserProfile:$false }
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

$cred = New-ProbeAccount $base
try {
  $p = $Port
  foreach ($identity in 'admin-elevated', 'admin-filtered', 'standard') {
    $p++
    $exe = New-Web "loopback-$identity"
    $rulesBefore = @(Get-ProgramRules $exe)
    $before = Get-Windows
    Start-Listener $exe $identity @('bind-pair', '--port', $p, '--excl', '--hold', '20000', '--tag', "loopback:$identity") $cred
    $prompt = Find-Prompt $before
    & $ProbeExe --out $out connect --port $p --addr 127.0.0.1 --tag "dial:127.0.0.1:$identity"
    & $ProbeExe --out $out connect --port $p --addr ::1 --tag "dial:::1:$identity"
    Rec ([ordered]@{ probe = 'fw-loopback'; identity = $identity; port = $p; exe = $exe
        windows = @($prompt | select Class, Title, Process); text = @($prompt | % { Get-WindowText $_.Handle })
        rules_before = $rulesBefore; rules_after = @(Get-ProgramRules $exe) })
    foreach ($w in $prompt) { Invoke-Button $w.Handle 'Cancel' | Out-Null }
    Get-Process climon2-web -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Seconds 1
  }
  # The control: a listener on every address.
  $p++
  $exe = New-Web 'control-wildcard'
  $before = Get-Windows
  Start-Listener $exe 'admin-elevated' @('bind', '--addr', '0.0.0.0', '--port', $p, '--listen', '--hold', '20000', '--tag', 'control') $null
  $prompt = Find-Prompt $before
  Rec ([ordered]@{ probe = 'fw-control'; port = $p; exe = $exe
      windows = @($prompt | select Class, Title, Process); rules_while_shown = @(Get-ProgramRules $exe) })
  foreach ($w in $prompt) { Invoke-Button $w.Handle 'Cancel' | Out-Null }
  Start-Sleep -Seconds 2
  Rec ([ordered]@{ probe = 'fw-control-after'; still_open = @(Get-NewWindows $before | ? { $_.Title } | select Class, Title, Process) })
}
finally {
  Get-Process climon2-web -ErrorAction SilentlyContinue | Stop-Process -Force
  $removed = @()
  Get-NetFirewallApplicationFilter | ? { $_.Program -like "$base\*" } | % { $r = $_ | Get-NetFirewallRule; $removed += "$($r.DisplayName) [$($r.Action)] $($_.Program)"; $r | Remove-NetFirewallRule }
  if (Test-Path "$base\listen.jsonl") { Copy-Item "$base\listen.jsonl" (Join-Path $ProbeResults 'firewall-listeners.jsonl') -Force }
  $left = @(Get-NetFirewallApplicationFilter | ? { $_.Program -like "$base\*" }).Count
  "cleanup (firewall): removed $($removed.Count) rules: $($removed -join '; '); rules left=$left" | Add-Content (Join-Path $ProbeResults 'cleanup.log')
  Remove-ProbeAccount $base 'firewall'
}
