# Item 10 of issue #976. Run it through a hidden console. With UAC off there is no standard
# prompt for an administrator, so the "standard" side is a filtered token made by
# `runas /trustlevel:0x20000`.
$part = Join-Path $PSScriptRoot 'filecheck-part.ps1'
$h = "$env:LOCALAPPDATA\climon2"
$version = (Get-ChildItem $h -Directory | Where-Object Name -match '^\d' | Select-Object -First 1).FullName
New-Item -ItemType Directory -Force C:\climon2-probe-shared | Out-Null
Copy-Item "$PSScriptRoot\..\target\release\plugprobe.exe" C:\climon2-probe-shared\climon2-transport-probe.exe -Force
$paths = @($version, "$version\c2.exe", "$h\plugins", "$h\plugins\climon2-transport-probe.exe",
    "$h\plugins-filtered", "$h\plugins-filtered\climon2-transport-probe.exe",
    'C:\climon2-probe-shared', 'C:\climon2-probe-shared\climon2-transport-probe.exe', $h)
$list = ($paths | ForEach-Object { "'$_'" }) -join ','
# Made by the filtered token, then by the full token; each then inspects everything.
$pwsh = (Get-Command pwsh).Source
runas /trustlevel:0x20000 "`"$pwsh`" -NoProfile -File `"$part`" -Tag made-filtered-only -Name plugins-filtered -Make -Inspect '$h'"
Start-Sleep -Seconds 12
& $part -Tag full-token -Name plugins -Make -Inspect $paths
runas /trustlevel:0x20000 "`"$pwsh`" -NoProfile -Command & '$part' -Tag filtered-token -Inspect $list"
Start-Sleep -Seconds 10
