# Probe 5: close budget. A chain of three close-watch processes (standing in
# for launcher > CLI > relay) runs in each host; the host is closed and the
# heartbeats show when Windows ended each process. Results:
# results\close-<host>-<run>.jsonl. Logoff and shutdown end the session that
# runs this script, so they are a manual check (see the research document).
param([int]$Runs = 3, [string[]]$Hosts = @('conhost', 'wt', 'inbox-conpty', 'bundled-conpty'))
$root = Split-Path $PSScriptRoot
. (Join-Path $PSScriptRoot 'fw-lib.ps1')
$exe = Join-Path $root 'target\release\probe.exe'
$conpty = 'C:\c2runner\conpty\1.25.261109001\conpty.dll'

Add-Type -Namespace W -Name U -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
'@

function Wait-Window([string]$class, [string]$title) {
  for ($i = 0; $i -lt 100; $i++) { $w = Get-Windows | ? { $_.Class -eq $class -and $_.Title -like "*$title*" } | Select-Object -First 1; if ($w) { return [IntPtr]$w.Handle }; Start-Sleep -Milliseconds 100 }
  throw "no window $class/$title"
}

foreach ($h in $Hosts) {
  for ($r = 0; $r -lt $Runs; $r++) {
    $out = Join-Path $root "results\close-$h-$r.jsonl"; Remove-Item $out -ErrorAction SilentlyContinue
    $title = "c2close-$h-$r"
    switch ($h) {
      'conhost' {
        # conhost.exe explicitly, so the default-terminal setting cannot move it into WT.
        Start-Process conhost.exe -ArgumentList "cmd /c title $title & `"$exe`" --out `"$out`" close-watch --tag $h --chain 2"
        Start-Sleep -Seconds 2
        $w = Wait-Window 'ConsoleWindowClass' $title
        Add-Content $out ('{"probe":"host-close","host":"' + $h + '","t_ms":' + [DateTimeOffset]::Now.ToUnixTimeMilliseconds() + '}')
        [W.U]::PostMessageW($w, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
      }
      'wt' {
        Start-Process wt.exe -ArgumentList "-w new --title $title --suppressApplicationTitle `"$exe`" --out `"$out`" close-watch --tag $h --chain 2"
        Start-Sleep -Seconds 3
        $w = Wait-Window 'CASCADIA_HOSTING_WINDOW_CLASS' $title
        Add-Content $out ('{"probe":"host-close","host":"' + $h + '","t_ms":' + [DateTimeOffset]::Now.ToUnixTimeMilliseconds() + '}')
        [W.U]::PostMessageW($w, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
      }
      'inbox-conpty' { & $exe --out $out pty-host --tag $h --chain 2 --after 1500 --linger 17000 }
      'bundled-conpty' { & $exe --out $out pty-host --tag $h --chain 2 --after 1500 --linger 17000 --conpty $conpty }
    }
    Start-Sleep -Seconds 17
  }
}
