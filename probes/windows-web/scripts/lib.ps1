# Helpers shared by the web monitor probes: visible top-level windows, a
# window's text and buttons through UI Automation, the firewall rules of one
# program, a screenshot of one window, and the temporary standard account.
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Win {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  public static List<string> List() {
    var r = new List<string>();
    EnumWindows((h, l) => {
      if (!IsWindowVisible(h)) return true;
      var t = new StringBuilder(512); GetWindowTextW(h, t, 512);
      var c = new StringBuilder(256); GetClassNameW(h, c, 256);
      uint pid; GetWindowThreadProcessId(h, out pid);
      r.Add(h.ToInt64() + "|" + pid + "|" + c + "|" + t);
      return true; }, IntPtr.Zero);
    return r;
  }
}
'@
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing

$ProbeRoot = Split-Path $PSScriptRoot
$ProbeExe = Join-Path $ProbeRoot 'target\release\probe.exe'
$ProbeResults = Join-Path $ProbeRoot 'results'
$ProbeAccount = 'c2probe'

function Get-Windows {
  [Win]::List() | % { $f = $_ -split '\|', 4; [pscustomobject]@{ Handle = [long]$f[0]; Pid = [int]$f[1]; Class = $f[2]; Title = $f[3]; Process = (Get-Process -Id $f[1] -ErrorAction SilentlyContinue).ProcessName } }
}

function Get-NewWindows($before) {
  $known = @{}; $before | % { $known[$_.Handle] = 1 }
  Get-Windows | ? { -not $known.ContainsKey($_.Handle) }
}

# The first visible window of $class whose title holds $title, waiting up to ten seconds.
function Wait-Window([string]$class, [string]$title) {
  for ($i = 0; $i -lt 100; $i++) {
    $w = Get-Windows | ? { $_.Class -eq $class -and $_.Title -like "*$title*" } | Select-Object -First 1
    if ($w) { return $w }
    Start-Sleep -Milliseconds 100
  }
  throw "no window $class/$title"
}

# Waits until $file holds $count lines that match $pattern, up to $seconds.
function Wait-Line([string]$file, [string]$pattern, [int]$count = 1, [int]$seconds = 20) {
  for ($i = 0; $i -lt $seconds * 10; $i++) {
    if ((Test-Path $file) -and @(Get-Content $file | Select-String -SimpleMatch $pattern).Count -ge $count) { return $true }
    Start-Sleep -Milliseconds 100
  }
  $false
}

function Close-Window([long]$handle) {
  [Win]::PostMessageW([IntPtr]$handle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
}

function Get-WindowText([long]$handle) {
  $el = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$handle)
  $all = $el.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
  $all | % { "$($_.Current.ControlType.ProgrammaticName.Replace('ControlType.',''))`t$($_.Current.Name)" } | ? { $_ -notmatch "`t$" }
}

function Invoke-Button([long]$handle, [string]$name) {
  $el = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$handle)
  $cond = New-Object System.Windows.Automation.AndCondition(
    (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)),
    (New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty, $name)))
  $b = $el.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
  if (-not $b) { return $false }
  $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); return $true
}

function Get-ProgramRules([string]$path) {
  Get-NetFirewallApplicationFilter | ? { $_.Program -eq $path } | % {
    $r = $_ | Get-NetFirewallRule
    [pscustomobject]@{ Name = $r.Name; DisplayName = $r.DisplayName; Action = "$($r.Action)"; Direction = "$($r.Direction)"; Profile = "$($r.Profile)"; Enabled = "$($r.Enabled)"; Protocol = ($r | Get-NetFirewallPortFilter).Protocol }
  }
}

# Saves one window as a PNG: what the window itself draws (PrintWindow with
# PW_RENDERFULLCONTENT), so that a window lying over it or an edge of the
# screen cannot spoil the picture. If Windows refuses, it saves what the
# screen shows inside the window's frame.
function Save-WindowPicture([long]$handle, [string]$path) {
  [Win]::SetForegroundWindow([IntPtr]$handle) | Out-Null
  Start-Sleep -Milliseconds 500
  $r = New-Object 'Win+Rect'
  [Win]::GetWindowRect([IntPtr]$handle, [ref]$r) | Out-Null
  $w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top
  $bmp = New-Object System.Drawing.Bitmap $w, $h
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $dc = $g.GetHdc()
  $drawn = [Win]::PrintWindow([IntPtr]$handle, $dc, 2)
  $g.ReleaseHdc($dc)
  if (-not $drawn) { $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size $w, $h)) }
  $g.Dispose()
  $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
  $bmp.Dispose()
}

# Creates the temporary standard account with a random password, and a
# folder it can write to that holds a copy of the probe. Returns its
# credential. Remove-ProbeAccount undoes all of it.
function New-ProbeAccount([string]$work) {
  New-Item -ItemType Directory -Force $work | Out-Null
  icacls $work /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null   # BUILTIN\Users: modify
  Copy-Item $ProbeExe (Join-Path $work 'probe.exe') -Force
  $pw = -join ((48..57 + 65..90 + 97..122) | Get-Random -Count 20 | % { [char]$_ }) + '!a1'
  $sec = ConvertTo-SecureString $pw -AsPlainText -Force
  New-LocalUser -Name $ProbeAccount -Password $sec -AccountNeverExpires -PasswordNeverExpires | Out-Null
  Add-LocalGroupMember -Group Users -Member $ProbeAccount
  New-Object System.Management.Automation.PSCredential($ProbeAccount, $sec)
}

function Remove-ProbeAccount([string]$work, [string]$what) {
  Remove-LocalUser -Name $ProbeAccount -ErrorAction SilentlyContinue
  Get-CimInstance Win32_UserProfile | ? { $_.LocalPath -like "*\$ProbeAccount*" } | Remove-CimInstance
  Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
  "cleanup ($what): $ProbeAccount removed=$(-not (Get-LocalUser $ProbeAccount -ErrorAction SilentlyContinue)); $work removed=$(-not (Test-Path $work))" |
    Add-Content (Join-Path $ProbeResults 'cleanup.log')
}

# Runs the copy of the probe in $work as the temporary account, hidden, and
# returns at once. Its lines go to $work\other.jsonl; Add-OtherLines moves
# them to $out.
function Start-AsProbeAccount([string]$work, $cred, [string[]]$probeArgs) {
  Start-Process -FilePath (Join-Path $work 'probe.exe') -ArgumentList (@('--out', "$work\other.jsonl") + $probeArgs) `
    -Credential $cred -WorkingDirectory $work -WindowStyle Hidden -LoadUserProfile:$false
}

function Add-OtherLines([string]$work, [string]$out, [string]$note) {
  $tmp = "$work\other.jsonl"
  if (Test-Path $tmp) { Get-Content $tmp | Add-Content $out; Remove-Item $tmp }
  else { Add-Content $out ('{"probe":"other-missing","note":"' + $note + '"}') }
}
