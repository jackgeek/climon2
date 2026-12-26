# Records the machine and the two hosts' versions, and only those host
# settings that change what the look probes measure: whether each is set,
# and to what. Result: results\environment.json. Run it first.
. (Join-Path $PSScriptRoot 'lib.ps1')
$cv = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'

function Read-Jsonc([string]$path) {
  if (-not (Test-Path $path)) { return $null }
  # Windows Terminal and VS Code allow comments and trailing commas.
  $text = (Get-Content -Raw $path) -replace '(?m)^\s*//.*$', '' -replace ',(\s*[}\]])', '$1'
  try { $text | ConvertFrom-Json -AsHashtable } catch { @{ unreadable = "$_" } }
}

$wtSettings = Read-Jsonc "$env:LOCALAPPDATA\Packages\Microsoft.WindowsTerminal_8wekyb3d8bbwe\LocalState\settings.json"
$wtDefaults = if ($wtSettings) { $wtSettings.profiles.defaults } else { $null }
$wtKeys = 'font', 'fontFace', 'builtinGlyphs', 'adjustIndistinguishableColors', 'intenseTextStyle', 'opacity', 'useAcrylic', 'suppressApplicationTitle', 'colorScheme', 'compatibility.kittyKeyboardMode'
$codeSettings = Read-Jsonc "$env:APPDATA\Code\User\settings.json"
$codeKeys = 'terminal.integrated.minimumContrastRatio', 'terminal.integrated.customGlyphs', 'terminal.integrated.gpuAcceleration',
  'terminal.integrated.rightClickBehavior', 'terminal.integrated.tabs.title', 'terminal.integrated.fontFamily', 'terminal.integrated.lineHeight',
  'terminal.integrated.letterSpacing', 'terminal.integrated.altClickMovesCursor', 'terminal.integrated.windowsUseConptyDll',
  'terminal.integrated.enableKittyKeyboardProtocol', 'editor.fontFamily', 'window.title', 'workbench.colorTheme'

[ordered]@{
  Product = "$($cv.ProductName) (EditionID $($cv.EditionID))"
  DisplayVersion = $cv.DisplayVersion
  Build = "$($cv.CurrentBuildNumber).$($cv.UBR)"
  Scaling = "$((Get-ItemProperty 'HKCU:\Control Panel\Desktop\WindowMetrics' -ErrorAction SilentlyContinue).AppliedDPI) dpi"
  WindowsTerminal = "$((Get-AppxPackage Microsoft.WindowsTerminal).Version)"
  WindowsTerminalSettingsSet = if ($wtDefaults) { $d = [ordered]@{}; foreach ($k in $wtKeys) { if ($wtDefaults.ContainsKey($k)) { $d[$k] = $wtDefaults[$k] } }; $d } else { 'no settings file or no profiles.defaults' }
  VSCode = "$((& code --version 2>$null) -join ' ')"
  VSCodeSettingsSet = if ($codeSettings) { $d = [ordered]@{}; foreach ($k in $codeKeys) { if ($codeSettings.ContainsKey($k)) { $d[$k] = $codeSettings[$k] } }; $d } else { 'no user settings file' }
  CascadiaFonts = @(Get-ChildItem "$env:WINDIR\Fonts", "$env:LOCALAPPDATA\Microsoft\Windows\Fonts" -Filter 'Cascadia*' -ErrorAction SilentlyContinue | % Name)
  PowerShell = "$($PSVersionTable.PSVersion)"
  Rust = "$(rustc -V)"
  Date = (Get-Date).ToString('yyyy-MM-dd')
} | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 (Join-Path $ProbeResults 'environment.json')
"wrote $(Join-Path $ProbeResults 'environment.json')"
