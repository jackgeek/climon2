# Item 10, the rest: the token of each side, and every file of the version folder.
$part = Join-Path $PSScriptRoot 'filecheck-part.ps1'
$h = "$env:LOCALAPPDATA\climon2"
$files = @(Get-ChildItem $h -Recurse -File -Depth 1 | Where-Object { $_.DirectoryName -match '\\\d[^\\]*$' -or $_.Name -in 'c2.exe', 'current' } | ForEach-Object FullName)
& $part -Tag version-files-full-token -Inspect $files
$pwsh = (Get-Command pwsh).Source
runas /trustlevel:0x20000 "`"$pwsh`" -NoProfile -Command & '$part' -Tag filtered-token-again -Inspect '$h'"
Start-Sleep -Seconds 8
Remove-Item "$h\plugins", "$h\plugins-filtered", 'C:\climon2-probe-shared' -Recurse -Force
