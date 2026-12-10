# Probe 1 helper: the firewall prompt (PickerHost, "Windows Security") does
# not expose its buttons to UI Automation, so this presses Cancel with the
# mouse on each open prompt in turn, at the position read from a screenshot
# of this VM's 3840x2160 desktop, and records the program rules before and
# after each press. Results: results\firewall-cancel.jsonl.
param([int]$X = 2020, [int]$Y = 1223)
$root = Split-Path $PSScriptRoot
. (Join-Path $PSScriptRoot 'fw-lib.ps1')
$out = Join-Path $root 'results\firewall-cancel.jsonl'
Add-Type -Namespace M -Name I -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
'@
function Snap { Get-NetFirewallApplicationFilter | ? { $_.Program -like 'C:\c2fw\*' -or $_.Program -like 'C:\c2probe-out\*' } | % { $r = $_ | Get-NetFirewallRule; "$($_.Program)|$($r.Action)|$($r.Profile)|$(($r | Get-NetFirewallPortFilter).Protocol)|$($r.DisplayName)" } | Sort-Object }
for ($i = 0; $i -lt 20; $i++) {
  $w = Get-Windows | ? { $_.Class -eq 'Shell_SystemDialogProxy' -and $_.Title -eq 'Windows Security' } | Select-Object -First 1
  if (-not $w) { break }
  $before = @(Snap)
  [M.I]::SetForegroundWindow([IntPtr]$w.Handle) | Out-Null
  Start-Sleep -Milliseconds 500
  [M.I]::SetCursorPos($X, $Y) | Out-Null
  [M.I]::mouse_event(0x2, 0, 0, 0, [IntPtr]::Zero); [M.I]::mouse_event(0x4, 0, 0, 0, [IntPtr]::Zero)
  Start-Sleep -Seconds 2
  $after = @(Snap)
  $gone = -not (Get-Windows | ? { $_.Handle -eq $w.Handle })
  [ordered]@{ probe = 'fw-cancel'; handle = $w.Handle; dialog_closed = $gone
    added = @($after | ? { $_ -notin $before }); removed = @($before | ? { $_ -notin $after }); rules_now = $after } | ConvertTo-Json -Compress | Add-Content $out
}
