# Helpers for the terminal look probes: the host window, its title and the
# names UI Automation gives its parts, a picture of it, synthetic mouse and
# key input, and the probe's paths. Window helpers follow
# probes/windows-web/scripts/lib.ps1 (#1431).
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Look {
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint f, UIntPtr e);
  public static void PerMonitorDpi() { SetProcessDpiAwarenessContext(new IntPtr(-4)); }
  public static string Title(IntPtr h) { var s = new StringBuilder(1024); GetWindowTextW(h, s, 1024); return s.ToString(); }
  public static void Move(int x, int y) { SetCursorPos(x, y); mouse_event(0x1, 0, 0, 0, UIntPtr.Zero); }
  // button: 0 left, 1 right
  public static void Down(int b) { mouse_event(b == 0 ? 0x2u : 0x8u, 0, 0, 0, UIntPtr.Zero); }
  public static void Up(int b) { mouse_event(b == 0 ? 0x4u : 0x10u, 0, 0, 0, UIntPtr.Zero); }
  public static void KeyDown(byte vk) { keybd_event(vk, 0, 0, UIntPtr.Zero); }
  public static void KeyUp(byte vk) { keybd_event(vk, 0, 2, UIntPtr.Zero); }
}
'@
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing
[Look]::PerMonitorDpi()

$ProbeRoot = Split-Path $PSScriptRoot
$ProbeExe = Join-Path $ProbeRoot 'target\release\probe.exe'
$ProbeResults = Join-Path $ProbeRoot 'results'
$VK = @{ Shift = 0x10; Ctrl = 0x11; Alt = 0x12; C = 0x43; Escape = 0x1B }

function Add-Record([string]$file, $record) {
  $record['t_ms'] = [math]::Round(([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()), 0)
  ($record | ConvertTo-Json -Compress -Depth 8) | Add-Content -Encoding utf8 $file
}

# Saves what the screen shows inside the window's frame as a PNG, and
# returns the window's rectangle on the screen.
function Save-WindowPicture([long]$handle, [string]$path) {
  [Look]::SetForegroundWindow([IntPtr]$handle) | Out-Null
  Start-Sleep -Milliseconds 400
  $r = New-Object 'Look+Rect'
  [Look]::GetWindowRect([IntPtr]$handle, [ref]$r) | Out-Null
  $w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top
  $bmp = New-Object System.Drawing.Bitmap $w, $h
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size $w, $h))
  $g.Dispose()
  $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
  $bmp.Dispose()
  $r
}

# The names UI Automation gives the window's tabs and title bar text that
# mention the probe's titles: where a host shows a title other than its
# window title (a VS Code terminal tab, a Windows Terminal tab).
function Get-TitleNames([long]$handle) {
  $el = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$handle)
  $all = $el.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
  @($all | % { $_.Current } | ? { $_.Name -match 'c2probe|climon2|🔗' } |
    % { "$($_.ControlType.ProgrammaticName.Replace('ControlType.',''))`t$($_.Name)" } | Select-Object -Unique)
}

# Code points of a string, so a title's 🔗 can be told from a stand-in.
function Get-CodePoints([string]$s) {
  $out = @(); for ($i = 0; $i -lt $s.Length; $i++) {
    $cp = [char]::ConvertToUtf32($s, $i); if ($cp -gt 0xFFFF) { $i++ }
    $out += ('U+{0:X4}' -f $cp)
  }; $out -join ' '
}
