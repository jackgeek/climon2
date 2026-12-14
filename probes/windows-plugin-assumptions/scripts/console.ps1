# Items 1, 3 and 4 of issue #976: the hidden console and Ctrl+Break, jobs, and handles.
# Run it through a hidden console: the probe is a console program.
#   pwsh -File console.ps1
$root = Split-Path -Parent $PSScriptRoot
$probe = Join-Path $root 'target\release\plugprobe.exe'
$out = Join-Path $root 'results\console'
New-Item -ItemType Directory -Force $out | Out-Null
foreach ($outer in 'none', 'plain', 'kill') {
    foreach ($end in 'job', 'close', 'stop', 'hostkill') {
        & $probe run --label "console/$outer-$end" --outer-job $outer --end $end -- --scenario console `
            > (Join-Path $out "outer-$outer-end-$end.jsonl")
    }
}
# The control: with no handle list the markers must be found, or the check sees nothing.
& $probe run --label 'console/no-handle-list' --end job --no-handle-list -- --scenario console `
    > (Join-Path $out 'control-no-handle-list.jsonl')
