# Runs on the self-hosted runner: copies the probe where the standard-user test
# account may write, runs as-standard-user.ps1 as that account and collects the results.
if (-not $env:CLIMON2_SECOND_ACCOUNT) { throw 'the runner has no second account' }
$copy = 'C:\Users\Public\climon2-probe-980'
Remove-Item $copy -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$copy\target\release" | Out-Null
Copy-Item scripts $copy -Recurse
Copy-Item target\release\scriptprobe.exe "$copy\target\release\"
icacls $copy /grant "$($env:CLIMON2_SECOND_ACCOUNT):(OI)(CI)M" | Out-Null
# A service cannot start a process under another logon with Start-Process -Credential
# (it dies with 0xC0000142), so the task scheduler logs the account on.
$action = New-ScheduledTaskAction -Execute 'C:\Program Files\PowerShell\7\pwsh.exe' -WorkingDirectory $copy `
    -Argument "-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command `"& '$copy\scripts\as-standard-user.ps1' *> '$copy\out.txt'`""
Register-ScheduledTask -TaskName climon2-probe-980 -Action $action -User "$env:COMPUTERNAME\$($env:CLIMON2_SECOND_ACCOUNT)" `
    -Password $env:CLIMON2_SECOND_ACCOUNT_PASSWORD -RunLevel Limited -Force | Out-Null
Start-ScheduledTask -TaskName climon2-probe-980
Start-Sleep 5
$waited = 0
while ((Get-ScheduledTask -TaskName climon2-probe-980).State -eq 'Running' -and $waited -lt 600) { Start-Sleep 5; $waited += 5 }
$info = Get-ScheduledTaskInfo -TaskName climon2-probe-980
"task result 0x$('{0:X}' -f $info.LastTaskResult) after about $waited s"
Unregister-ScheduledTask -TaskName climon2-probe-980 -Confirm:$false
Get-Content "$copy\out.txt" -ErrorAction SilentlyContinue | Select-Object -First 40
New-Item -ItemType Directory -Force results\standard-user | Out-Null
Copy-Item "$copy\results\standard-user\*" results\standard-user\ -ErrorAction SilentlyContinue
"runner account: $(whoami); session: $((Get-Process -Id $PID).SessionId)" >> results\standard-user\env.txt
Get-Content results\standard-user\env.txt
Remove-Item $copy -Recurse -Force -ErrorAction SilentlyContinue
