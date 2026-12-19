# Probe 1: the web monitor's loopback listeners and every other bind of
# their port. Run elevated. Creates the temporary standard account c2probe
# and C:\c2webprobe, and removes both at the end.
# Result: results\exclusive.jsonl.
#
# Part A, the web monitor first: `bind-pair` (127.0.0.1 and ::1, plain or
# with SO_EXCLUSIVEADDRUSE) listens, then a second socket tries each address
# and option from the same account and from the second one. Three dials, to
# 127.0.0.1, ::1 and localhost, show who answers.
# Part B, another program first: it holds an address, then `bind-pair` with
# SO_EXCLUSIVEADDRUSE tries to start, as a web monitor would find its port
# taken.
param([int]$Port = 47410)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lib.ps1')
$work = 'C:\c2webprobe'
$out = Join-Path $ProbeResults 'exclusive.jsonl'
Remove-Item $out -ErrorAction SilentlyContinue
$cred = New-ProbeAccount $work

$others = @(
  @{ name = '127.0.0.1'; args = @('--addr', '127.0.0.1') },
  @{ name = '::1'; args = @('--addr', '::1') },
  @{ name = '0.0.0.0'; args = @('--addr', '0.0.0.0') },
  @{ name = '::'; args = @('--addr', '::') },
  @{ name = '::dual'; args = @('--addr', '::', '--dual') }
)
$script:case = 0

# Tags hold no space: Start-Process joins its arguments with spaces.
function Name-Opts([string[]]$o) { if ($o) { ($o -join '').Replace('--', '') } else { 'plain' } }

function Start-Other([string]$user, [string[]]$a) {
  if ($user -eq 'same') { Start-Process -FilePath $ProbeExe -WindowStyle Hidden -ArgumentList (@('--out', $out) + $a) }
  else { Start-AsProbeAccount $work $cred $a }
}

function Dial([int]$p, [string]$tag) {
  & $ProbeExe --out $out connect --port $p --addr 127.0.0.1 --tag "dial:127.0.0.1:$tag"
  & $ProbeExe --out $out connect --port $p --addr ::1 --tag "dial:::1:$tag"
  & $ProbeExe --out $out connect --port $p --host localhost --tag "dial:localhost:$tag"
}

try {
  # Part A.
  foreach ($webOpts in @(@(), @('--excl'))) {
    foreach ($user in 'same', 'other') {
      foreach ($o in $others) {
        foreach ($opt in @(@(), @('--reuse'), @('--excl'))) {
          $p = $Port + $script:case; $script:case++
          $tag = "A/web=$(Name-Opts $webOpts)/second=$user,$($o.name),$(Name-Opts $opt)"
          Start-Process -FilePath $ProbeExe -WindowStyle Hidden -ArgumentList (@('--out', $out, 'bind-pair', '--port', $p, '--hold', '7000', '--tag', "web:$tag") + $webOpts)
          Start-Sleep -Milliseconds 800
          Start-Other $user (@('bind', '--port', $p, '--listen', '--hold', '4000', '--tag', "second:$tag") + $o.args + $opt)
          Start-Sleep -Milliseconds 2000
          Dial $p $tag
          Start-Sleep -Milliseconds 5000
          if ($user -eq 'other') { Add-OtherLines $work $out $tag }
          Add-Content $out ('{"probe":"case-end","tag":"' + $tag + '"}')
        }
      }
    }
  }
  # Part B.
  foreach ($user in 'same', 'other') {
    foreach ($o in $others) {
      foreach ($opt in @(@(), @('--excl'))) {
        $p = $Port + $script:case; $script:case++
        $tag = "B/first=$user,$($o.name),$(Name-Opts $opt)/web=excl"
        Start-Other $user (@('bind', '--port', $p, '--listen', '--hold', '7000', '--tag', "first:$tag") + $o.args + $opt)
        Start-Sleep -Milliseconds 2000
        Start-Process -FilePath $ProbeExe -WindowStyle Hidden -ArgumentList @('--out', $out, 'bind-pair', '--port', $p, '--hold', '4000', '--excl', '--tag', "web:$tag")
        Start-Sleep -Milliseconds 800
        Dial $p $tag
        Start-Sleep -Milliseconds 5000
        if ($user -eq 'other') { Add-OtherLines $work $out $tag }
        Add-Content $out ('{"probe":"case-end","tag":"' + $tag + '"}')
      }
    }
  }
}
finally {
  Get-Process probe -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Remove-ProbeAccount $work 'exclusive'
}
