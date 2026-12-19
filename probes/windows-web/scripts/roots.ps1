# Probe 6: the web monitor's outbound HTTPS client on Windows (ADR 0024).
# Needs the probe built with `--features https`. It asks one host of each
# push service for its root page, and one host whose certificate no
# authority vouches for, then lists the libraries the process loaded. It
# sends nothing but the request line and the client's own headers. The
# last host is unreliable: when it resets the connection or times out, the
# try shows nothing, so run the script again.
# Result: results\roots.jsonl and results\roots-build.json.
param([string[]]$Urls = @(
    'https://fcm.googleapis.com/',
    'https://updates.push.services.mozilla.com/',
    'https://web.push.apple.com/',
    'https://wns2-par02p.notify.windows.com/',
    'https://self-signed.badssl.com/'
  ))
. (Join-Path $PSScriptRoot 'lib.ps1')
$out = Join-Path $ProbeResults 'roots.jsonl'
Remove-Item $out -ErrorAction SilentlyContinue
$a = @('--out', $out, 'roots'); foreach ($u in $Urls) { $a += @('--url', $u) }
& $ProbeExe @a
# What the build of the TLS library found on this machine.
[ordered]@{
  nasm = "$((Get-Command nasm -ErrorAction SilentlyContinue).Source)"
  cmake = "$((Get-Command cmake -ErrorAction SilentlyContinue).Source)"
  cl = "$((Get-Command cl -ErrorAction SilentlyContinue).Source)"
  rustc = "$(rustc -V)"
} | ConvertTo-Json | Set-Content (Join-Path $ProbeResults 'roots-build.json')
