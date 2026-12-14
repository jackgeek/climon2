# Runs as-standard-user.ps1 as a standard-user account from the owner's desktop session, and
# collects the results. The account is the gate's second account; its password is read from
# the file named by -EnvFile and is never written anywhere.
#   pwsh -File run-standard-user.ps1 -EnvFile C:\c2runner\actions-runner\.env
param([Parameter(Mandatory)] [string] $EnvFile, [string] $Account = 'c2second')
$root = Split-Path -Parent $PSScriptRoot
$probes = Split-Path -Parent $root
$copy = 'C:\Users\Public\climon2-probe-976'
Remove-Item $copy -Recurse -Force -ErrorAction SilentlyContinue
foreach ($name in 'windows-plugin-assumptions', 'windows-script-interpreter') {
    New-Item -ItemType Directory -Force "$copy\$name\target\release" | Out-Null
    Copy-Item "$probes\$name\scripts" "$copy\$name" -Recurse
    Copy-Item "$probes\$name\target\release\*.exe" "$copy\$name\target\release\"
}
icacls $copy /grant "${Account}:(OI)(CI)M" | Out-Null
$line = (Get-Content $EnvFile) -match '^CLIMON2_SECOND_ACCOUNT_PASSWORD=' | Select-Object -First 1
$password = ConvertTo-SecureString ($line -replace '^[^=]+=', '') -AsPlainText -Force
$credential = [pscredential]::new("$env:COMPUTERNAME\$Account", $password)
$p = Start-Process 'C:\Program Files\PowerShell\7\pwsh.exe' -Credential $credential -LoadUserProfile -UseNewEnvironment `
    -WorkingDirectory $copy -WindowStyle Hidden -PassThru -Wait -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass',
    '-Command', "& '$copy\windows-plugin-assumptions\scripts\as-standard-user.ps1' *> '$copy\out.txt'"
"exit code $($p.ExitCode)"
Get-Content "$copy\out.txt" -ErrorAction SilentlyContinue | Select-Object -First 40
Copy-Item "$copy\windows-plugin-assumptions\results\*" "$root\results\" -Recurse -Force
Copy-Item "$copy\windows-script-interpreter\results\standard-user" "$root\results\standard-user\interpreter" -Recurse -Force
