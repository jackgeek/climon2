# Runs the start, conversation, job, ending, window and handle measurements of
# issue #980 for one interpreter executable, and writes one .jsonl per run.
#
#   pwsh -File measure.ps1 -Install <results subfolder> -Label <name> -Exe <full path> [-Kind python|node]
#
# Run it through a hidden console: the probe is a console program.
param(
    [Parameter(Mandatory)] [string] $Install,
    [Parameter(Mandatory)] [string] $Label,
    [Parameter(Mandatory)] [string] $Exe,
    [ValidateSet('python', 'node')] [string] $Kind = 'python',
    [int] $Timeout = 30,
    [string[]] $Only
)
$root = Split-Path -Parent $PSScriptRoot
$probe = Join-Path $root 'target\release\scriptprobe.exe'
$script = Join-Path $root "scripts\$Kind\climon2-transport-probe"
$out = Join-Path $root "results\$Install"
$cwd = Join-Path $env:TEMP 'climon2-probe-home'
New-Item -ItemType Directory -Force $out, $cwd | Out-Null
# The tool shell that runs this sets PYTHONIOENCODING; a plugin host would not.
Remove-Item env:PYTHONIOENCODING, env:PYTHONUTF8 -ErrorAction SilentlyContinue

$runs = @(
    @('attr', 'job', 'raw'), @('assign', 'job', 'raw'), @('none', 'job', 'raw'),
    @('assign', 'hostkill', 'raw'), @('assign', 'stdin', 'raw'), @('none', 'stdin', 'raw')
)
if ($Kind -eq 'python') { $runs += , @('assign', 'job', 'reconfigure') }
foreach ($run in $runs) {
    $name = "$Label-$($run[0])-$($run[1])-$($run[2])"
    if ($Only -and $name -notin $Only) { continue }
    & $probe run --label "$Install/$name" --exe $Exe --script $script --job $run[0] --end $run[1] `
        --mode $run[2] --cwd $cwd --timeout $Timeout > (Join-Path $out "$name.jsonl")
}
