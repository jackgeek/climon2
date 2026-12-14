# Runs on the self-hosted runner: copies the probe where the standard-user test
# account may write, runs as-standard-user.ps1 as that account and collects the results.
if (-not $env:CLIMON2_SECOND_ACCOUNT) { throw 'the runner has no second account' }
$copy = 'C:\Users\Public\climon2-probe-980'
Remove-Item $copy -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$copy\target\release" | Out-Null
Copy-Item scripts $copy -Recurse
Copy-Item target\release\scriptprobe.exe "$copy\target\release\"
icacls $copy /grant "$($env:CLIMON2_SECOND_ACCOUNT):(OI)(CI)M" | Out-Null
$secure = ConvertTo-SecureString $env:CLIMON2_SECOND_ACCOUNT_PASSWORD -AsPlainText -Force
$credential = [pscredential]::new("$env:COMPUTERNAME\$($env:CLIMON2_SECOND_ACCOUNT)", $secure)
$process = Start-Process 'C:\Program Files\PowerShell\7\pwsh.exe' -Credential $credential -LoadUserProfile -WorkingDirectory $copy -PassThru -Wait `
    -RedirectStandardOutput "$copy\out.txt" -RedirectStandardError "$copy\err.txt" `
    -ArgumentList '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', "$copy\scripts\as-standard-user.ps1"
"exit code $($process.ExitCode)"
Get-Content "$copy\out.txt", "$copy\err.txt" -ErrorAction SilentlyContinue | Select-Object -First 40
New-Item -ItemType Directory -Force results\standard-user | Out-Null
Copy-Item "$copy\results\standard-user\*" results\standard-user\ -ErrorAction SilentlyContinue
"runner account: $(whoami); session: $((Get-Process -Id $PID).SessionId)" >> results\standard-user\env.txt
Get-Content results\standard-user\env.txt
Remove-Item $copy -Recurse -Force -ErrorAction SilentlyContinue
