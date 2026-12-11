# Helpers for the firewall probe: list visible top-level windows, read a
# window's text through UI Automation, and press one of its buttons.
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Win {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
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
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes

function Get-Windows {
  [Win]::List() | % { $f = $_ -split '\|', 4; [pscustomobject]@{ Handle = [long]$f[0]; Pid = [int]$f[1]; Class = $f[2]; Title = $f[3]; Process = (Get-Process -Id $f[1] -ErrorAction SilentlyContinue).ProcessName } }
}

function Get-NewWindows($before) {
  $known = @{}; $before | % { $known[$_.Handle] = 1 }
  Get-Windows | ? { -not $known.ContainsKey($_.Handle) }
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
