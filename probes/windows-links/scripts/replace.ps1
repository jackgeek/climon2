# Probe 3: replace a key file under sharing, and Defender's hold on a fresh
# file. Results: results\replace.jsonl, results\defender.jsonl. Creates and
# removes a folder under %USERPROFILE% (where climon2 home lives).
param([int]$N = 200, [switch]$SkipDefender, [switch]$OnlyDefender, [switch]$Posix)
$root = Split-Path $PSScriptRoot
$exe = Join-Path $root 'target\release\probe.exe'
$out = Join-Path $root ('results\replace' + $(if ($Posix) { '-posix' } else { '' }) + '.jsonl')
if ($Posix) { $env:PROBE_POSIX_RENAME = '1' } else { Remove-Item Env:PROBE_POSIX_RENAME -ErrorAction SilentlyContinue }
$dout = Join-Path $root 'results\defender.jsonl'
if (-not $OnlyDefender) { Remove-Item $out -ErrorAction SilentlyContinue }
if (-not $SkipDefender) { Remove-Item $dout -ErrorAction SilentlyContinue }
$dir = Join-Path $env:USERPROFILE ".c2probe-replace-$PID"; New-Item -ItemType Directory $dir | Out-Null
$key = Join-Path $dir 'identity.key'

if (-not $OnlyDefender) {
foreach ($share in 'rwd', 'rw', 'r') {
  foreach ($wt in $true, $false) {
    Set-Content $key 'old' -NoNewline
    $h = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList '--out', $out, 'hold-open', '--path', $key, '--share', $share, '--hold', '2500'
    Start-Sleep -Milliseconds 500
    $a = @('--out', $out, 'replace', '--path', $key, '--contents', "new-$share", '--retry-ms', '1000', '--tag', "holder-share=$share")
    if (-not $wt) { $a += '--no-wt' }
    & $exe @a
    $h.WaitForExit()
    # After the holder has gone, the same replace once more.
    & $exe --out $out replace --path $key --contents "after-$share" --tag "after-holder-share=$share"
    Remove-Item $key -ErrorAction SilentlyContinue
  }
}

}
if (-not $SkipDefender) {
& $exe --out $dout defender --dir $dir --n $N --kind key
& $exe --out $dout defender --dir $dir --n ([math]::Max(20, $N / 10)) --kind pe --pe $exe
}

Remove-Item $dir -Recurse -Force
"cleanup: replace dir $dir removed=$(-not (Test-Path $dir))" | Add-Content (Join-Path $root 'results\cleanup.log')
