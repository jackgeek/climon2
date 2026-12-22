# Records the machine the probes run on. Result: results\environment.json.
# Run it first, from the session the other scripts will run in.
. (Join-Path $PSScriptRoot 'lib.ps1')
$cv = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
$cs = Get-CimInstance Win32_ComputerSystem
$mp = Get-MpComputerStatus -ErrorAction SilentlyContinue
$console = Get-ItemProperty 'HKCU:\Console' -ErrorAction SilentlyContinue
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
[ordered]@{
  Product = "$($cv.ProductName) (EditionID $($cv.EditionID))"
  DisplayVersion = $cv.DisplayVersion
  Build = "$($cv.CurrentBuildNumber).$($cv.UBR)"
  Machine = "$($cs.Manufacturer) $($cs.Model), $($cs.NumberOfLogicalProcessors) logical processors, $([math]::Round($cs.TotalPhysicalMemory / 1GB)) GB"
  Uac = "EnableLUA=$((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System').EnableLUA)"
  Elevated = $admin
  Defender = if ($mp) { "$($mp.AMProductVersion), engine $($mp.AMEngineVersion), signatures $($mp.AntivirusSignatureVersion), real-time $($mp.RealTimeProtectionEnabled)" } else { 'not available' }
  FirewallProfiles = @(Get-NetFirewallProfile | % { "$($_.Name): enabled=$($_.Enabled) notifyOnListen=$($_.NotifyOnListen)" })
  NetworkCategory = @(Get-NetConnectionProfile | % { "$($_.InterfaceAlias): $($_.NetworkCategory)" })
  LoopbackAddresses = @(Get-NetIPAddress -InterfaceAlias 'Loopback*' -ErrorAction SilentlyContinue | % { $_.IPAddress })
  LocalhostResolves = @([System.Net.Dns]::GetHostAddresses('localhost') | % { "$_" })
  WindowsTerminal = "$((Get-AppxPackage Microsoft.WindowsTerminal).Version)"
  VSCode = if (Get-Command code -ErrorAction SilentlyContinue) { "$((& code --version 2>$null) -join ' ')" } else { 'not installed' }
  PowerShell = "$($PSVersionTable.PSVersion)"
  Rust = "$(rustc -V)"
  ConsoleFont = "face=$($console.FaceName) size=0x$('{0:x}' -f $console.FontSize)"
  Session = "session $((Get-Process -Id $PID).SessionId), interactive=$([Environment]::UserInteractive), architecture=$env:PROCESSOR_ARCHITECTURE"
  Date = (Get-Date).ToString('yyyy-MM-dd')
} | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $ProbeResults 'environment.json')
