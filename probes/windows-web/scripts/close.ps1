# Probe 3: what a closing console leaves the web monitor to close its web
# views. Run in the interactive session. In each host a chain of processes
# runs (`views-serve --chain`), the newest holding the loopback connections
# of `views-client`, which runs outside the console. The host's window is
# then closed, and the lines show when each process got its event, when the
# Close frames were written, what each connection received, and when Windows
# ended each process.
# Result: results\close-<host>-<mode>-<run>.jsonl.
# Sign-out and shutdown end the session that runs this script, so they stay
# a check by hand, as for #545.
param(
  [int]$Runs = 2,
  [string[]]$Hosts = @('conhost', 'wt'),
  [string[]]$Modes = @('return', 'exit', 'linger'),
  [int]$Views = 16,
  [int]$Chain = 2,
  [int]$Port = 47500
)
. (Join-Path $PSScriptRoot 'lib.ps1')
$n = 0
foreach ($h in $Hosts) {
  foreach ($mode in $Modes) {
    for ($r = 0; $r -lt $Runs; $r++) {
      $out = Join-Path $ProbeResults "close-$h-$mode-$r.jsonl"; Remove-Item $out -ErrorAction SilentlyContinue
      $p = $Port + $n; $n++
      $title = "c2webclose-$h-$mode-$r"
      $serve = "`"$ProbeExe`" --out `"$out`" views-serve --tag $h --chain $Chain --views $Views --port $p --mode $mode"
      switch ($h) {
        # conhost.exe explicitly, so the default-terminal setting cannot move it into Windows Terminal.
        'conhost' { Start-Process conhost.exe -ArgumentList "cmd /c title $title & $serve"; $class = 'ConsoleWindowClass' }
        'wt' { Start-Process wt.exe -ArgumentList "-w new --title $title --suppressApplicationTitle $serve"; $class = 'CASCADIA_HOSTING_WINDOW_CLASS' }
      }
      if (-not (Wait-Line $out 'views-listening')) { Add-Content $out '{"probe":"script-error","note":"the server never listened"}'; continue }
      Start-Process -FilePath $ProbeExe -WindowStyle Hidden -ArgumentList @('--out', $out, 'views-client', '--views', $Views, '--port', $p, '--tag', 'browsers')
      if (-not (Wait-Line $out 'views-ready')) { Add-Content $out '{"probe":"script-error","note":"the views never connected"}' }
      Start-Sleep -Seconds 1
      $w = Wait-Window $class $title
      Add-Content $out ('{"probe":"host-close","host":"' + $h + '","t_ms":' + [DateTimeOffset]::Now.ToUnixTimeMilliseconds() + '}')
      Close-Window $w.Handle
      # Each process that never returns is given five seconds in turn.
      if ($mode -eq 'linger') { Start-Sleep -Seconds (5 * ($Chain + 2) + 3) } else { Start-Sleep -Seconds 5 }
      Get-Process probe -ErrorAction SilentlyContinue | ? { $_.Path -eq $ProbeExe } | % {
        Add-Content $out ('{"probe":"survivor","survivor_pid":' + $_.Id + '}'); $_ | Stop-Process -Force
      }
    }
  }
}
