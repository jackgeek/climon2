# Records what Windows Terminal sends for real key presses, with and without
# the kitty keyboard protocol's disambiguate flag (#2109).
#
# Run it as the only tab of a new Windows Terminal window:
#   wt.exe -w new pwsh -NoProfile -File <path>\keys.ps1 -Out <folder>
#
# It presses keys with SendInput, so it takes over the keyboard for about two
# minutes. It presses only while its own window is in front, waits up to two
# minutes for that, and stops if another window comes to the front. It leaves
# out the chords Windows or Windows Terminal act on by closing, opening,
# switching, pasting or resizing something.
#
# Each phase reads the console's input records in one of two modes:
#   vt      ENABLE_VIRTUAL_TERMINAL_INPUT on, as the monitor reads
#   records the mode off: keys the host sent in win32-input-mode arrive as
#           whole key records, with a record for each modifier key and each
#           release; keys it sent as VT sequences do not
param([Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class Keys {
    [StructLayout(LayoutKind.Explicit, Size = 40)]
    struct Input {
        [FieldOffset(0)] public uint Type;
        [FieldOffset(8)] public ushort Vk;
        [FieldOffset(10)] public ushort Scan;
        [FieldOffset(12)] public uint Flags;
    }
    [StructLayout(LayoutKind.Explicit, Size = 20)]
    struct Record {
        [FieldOffset(0)] public ushort Type;
        [FieldOffset(4)] public int Down;
        [FieldOffset(8)] public ushort Repeat;
        [FieldOffset(10)] public ushort Vk;
        [FieldOffset(12)] public ushort Scan;
        [FieldOffset(14)] public ushort Unit;
        [FieldOffset(16)] public uint State;
    }
    delegate bool Handler(uint kind);

    [DllImport("user32.dll", SetLastError = true)] static extern uint SendInput(uint count, Input[] inputs, int size);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, IntPtr process);
    [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint thread);
    [DllImport("user32.dll")] static extern short VkKeyScanExW(char c, IntPtr layout);
    [DllImport("user32.dll")] static extern uint MapVirtualKeyExW(uint code, uint kind, IntPtr layout);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int vk);
    [DllImport("user32.dll")] static extern short GetKeyState(int vk);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateFileW(string name, uint access, uint share, IntPtr security, uint disposition, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool GetConsoleMode(IntPtr handle, out uint mode);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetConsoleMode(IntPtr handle, uint mode);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool ReadConsoleInputW(IntPtr handle, [Out] Record[] records, uint size, out uint read);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool WriteConsoleW(IntPtr handle, string text, uint size, out uint written, IntPtr reserved);
    [DllImport("kernel32.dll")] static extern bool SetConsoleCtrlHandler(Handler handler, bool add);

    static IntPtr input, output;
    static uint inputMode, outputMode;
    static string title;
    static readonly List<string> heard = new List<string>();
    static readonly StringBuilder text = new StringBuilder();
    static long last;
    static readonly Handler ignore = kind => { Note("control-event:" + kind, null); return true; };

    static void Note(string what, string typed) {
        lock (heard) { heard.Add(what); if (typed != null) text.Append(typed); last = Environment.TickCount; }
    }

    public static void Open(string windowTitle) {
        title = windowTitle;
        input = CreateFileW("CONIN$", 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
        output = CreateFileW("CONOUT$", 0xC0000000, 3, IntPtr.Zero, 3, 0, IntPtr.Zero);
        if (!GetConsoleMode(input, out inputMode) || !GetConsoleMode(output, out outputMode)) throw new Exception("no console");
        SetConsoleMode(output, outputMode | 1 | 4);
        SetConsoleCtrlHandler(ignore, true);
        Mode(true);
        Write("\x1b]2;" + title + "\x1b\\");
        var reader = new Thread(Read) { IsBackground = true };
        reader.Start();
    }

    public static void Close() {
        SetConsoleMode(input, inputMode);
        SetConsoleMode(output, outputMode);
    }

    // Processed input stays off, so Ctrl+C is read as a key.
    public static void Mode(bool vt) {
        if (!SetConsoleMode(input, vt ? 0x200u : 0u)) throw new Exception("input mode");
    }

    public static void Write(string value) {
        uint written;
        WriteConsoleW(output, value, (uint)value.Length, out written, IntPtr.Zero);
    }

    static void Read() {
        var records = new Record[128];
        uint read;
        while (ReadConsoleInputW(input, records, 128, out read)) {
            for (int i = 0; i < read; i++) {
                var r = records[i];
                if (r.Type != 1) continue;
                Note((r.Down != 0 ? "down" : "up") + " vk=" + r.Vk + " scan=" + r.Scan + " unit=" + r.Unit + " state=" + r.State + " repeat=" + r.Repeat,
                    r.Down != 0 && r.Unit != 0 ? ((char)r.Unit).ToString() : null);
            }
        }
    }

    public static bool InFront() {
        var name = new StringBuilder(256);
        GetWindowTextW(GetForegroundWindow(), name, 256);
        return name.ToString().Contains(title);
    }

    static IntPtr Layout() { return GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), IntPtr.Zero)); }
    public static string LayoutName() { return "0x" + Layout().ToInt64().ToString("X"); }
    public static bool NumLock() { return (GetKeyState(0x90) & 1) != 0; }

    public static bool ModifierHeld() {
        foreach (int vk in new[] { 0x10, 0x11, 0x12, 0x5B, 0x5C }) if ((GetAsyncKeyState(vk) & 0x8000) != 0) return true;
        return false;
    }

    static Input Event(ushort vk, ushort scan, bool extended, bool up) {
        return new Input { Type = 1, Vk = vk, Scan = scan, Flags = (extended ? 1u : 0u) | (up ? 2u : 0u) };
    }

    // The virtual key that types c on the window's layout; adds the layout's Shift.
    public static int Vk(char c) {
        short scan = VkKeyScanExW(c, Layout());
        if (scan == -1 || (scan >> 8 & 6) != 0) return -1;
        return (scan & 0xFF) | ((scan >> 8 & 1) << 8);
    }

    public static void Forget() { lock (heard) { heard.Clear(); text.Clear(); last = Environment.TickCount; } }

    // Waits until nothing has arrived for quiet ms, at least that long.
    public static string[] Heard(int quiet) {
        for (;;) {
            long since;
            lock (heard) since = Environment.TickCount - last;
            if (since >= quiet) break;
            Thread.Sleep(10);
        }
        lock (heard) {
            var all = new List<string> { text.ToString() };
            all.AddRange(heard);
            return all.ToArray();
        }
    }

    public static void Press(int vk, int scan, bool extended, bool ctrl, bool alt, bool shift) {
        var held = new List<Input[]>();
        if (ctrl) held.Add(new[] { Event(0x11, 0x1D, false, false), Event(0x11, 0x1D, false, true) });
        if (alt) held.Add(new[] { Event(0x12, 0x38, false, false), Event(0x12, 0x38, false, true) });
        if (shift) held.Add(new[] { Event(0x10, 0x2A, false, false), Event(0x10, 0x2A, false, true) });
        if (scan == 0) scan = (int)MapVirtualKeyExW((uint)vk, 0, Layout());
        var all = new List<Input>();
        foreach (var pair in held) all.Add(pair[0]);
        all.Add(Event((ushort)vk, (ushort)scan, extended, false));
        all.Add(Event((ushort)vk, (ushort)scan, extended, true));
        held.Reverse();
        foreach (var pair in held) all.Add(pair[1]);
        if (SendInput((uint)all.Count, all.ToArray(), Marshal.SizeOf(typeof(Input))) != all.Count)
            throw new Exception("SendInput failed: " + Marshal.GetLastWin32Error());
    }
}
'@

# Keys that are not characters: virtual key, whether it is an extended key,
# and the scan code where Windows has none to look up.
$named = @{
    Enter = 0x0D, $false; Tab = 0x09, $false; Backspace = 0x08, $false; Escape = 0x1B, $false; Space = 0x20, $false
    Up = 0x26, $true; Down = 0x28, $true; Left = 0x25, $true; Right = 0x27, $true
    Home = 0x24, $true; End = 0x23, $true; PageUp = 0x21, $true; PageDown = 0x22, $true
    Insert = 0x2D, $true; Delete = 0x2E, $true
    F1 = 0x70, $false; F2 = 0x71, $false; F3 = 0x72, $false; F4 = 0x73, $false; F5 = 0x74, $false; F12 = 0x7B, $false
    Break = 0x03, $true, 0x46
}
$chords = @(
    'a', 'A', '1', '!', '/', '?', '[', 'Space'
    'Enter', 'Tab', 'Backspace', 'Escape', 'Up', 'Down', 'Left', 'Right', 'Home', 'End', 'PageUp', 'PageDown', 'Insert', 'Delete'
    'F1', 'F2', 'F3', 'F4', 'F5', 'F12'
    'Shift+Space', 'Shift+Enter', 'Shift+Tab', 'Shift+Backspace', 'Shift+Escape', 'Shift+Up', 'Shift+Left', 'Shift+Home', 'Shift+PageUp', 'Shift+Delete', 'Shift+F1', 'Shift+F3', 'Shift+F5'
    'Ctrl+a', 'Ctrl+b', 'Ctrl+c', 'Ctrl+g', 'Ctrl+h', 'Ctrl+i', 'Ctrl+m', 'Ctrl+o', 'Ctrl+s', 'Ctrl+1', 'Ctrl+[', 'Ctrl+]', 'Ctrl+\', 'Ctrl+/', 'Ctrl+Space'
    'Ctrl+Enter', 'Ctrl+Backspace', 'Ctrl+Up', 'Ctrl+Left', 'Ctrl+Home', 'Ctrl+PageUp', 'Ctrl+Delete', 'Ctrl+F1', 'Ctrl+F5', 'Ctrl+F12'
    'Alt+a', 'Alt+x', 'Alt+1', 'Alt+/', 'Alt+[', 'Alt+Backspace', 'Alt+Up', 'Alt+Down', 'Alt+Left', 'Alt+Home', 'Alt+PageUp', 'Alt+F1', 'Alt+F5'
    'Alt+Shift+x', 'Ctrl+Shift+s', 'Ctrl+Shift+x', 'Ctrl+Shift+Enter', 'Ctrl+Shift+Left'
    'Ctrl+Alt+g', 'Ctrl+Alt+x', 'Ctrl+Alt+Shift+x'
    'Ctrl+Break'
)

$log = Join-Path $Out 'keys.jsonl'
function Save($entry) { $entry | ConvertTo-Json -Compress -Depth 5 | Add-Content -Encoding utf8 $log }
function Show($value) { -join ($value.ToCharArray() | ForEach-Object { if ([int]$_ -lt 32 -or [int]$_ -gt 126) { '\x{0:x2}' -f [int]$_ } else { $_ } }) }
function Ask($what, $query) {
    [Keys]::Forget(); [Keys]::Write($query)
    Save ([ordered]@{ ask = $what; reply = Show ([Keys]::Heard(300))[0] })
}
function Press($phase, $chord) {
    $parts = $chord -split '\+'
    $name = $parts[-1]
    $scan = 0
    $shift = $parts[0..($parts.Count - 1)] -contains 'Shift'
    if ($name.Length -eq 1) {
        $vk = [Keys]::Vk([char]$name)
        if ($vk -lt 0) { Save ([ordered]@{ phase = $phase; chord = $chord; skipped = 'needs AltGr on this layout' }); return }
        $shift = $shift -or ($vk -band 0x100)
        $vk = $vk -band 0xFF; $extended = $false
    } else {
        $vk = $named[$name][0]; $extended = $named[$name][1]
        if ($named[$name].Count -gt 2) { $scan = $named[$name][2] }
    }
    if (-not [Keys]::InFront()) { throw "another window came to the front before $phase $chord" }
    if ([Keys]::ModifierHeld()) { throw "a modifier key is held before $phase $chord" }
    [Keys]::Forget()
    [Keys]::Press($vk, $scan, $extended, $parts -contains 'Ctrl', $parts -contains 'Alt', $shift)
    $got = [Keys]::Heard(120)
    Save ([ordered]@{ phase = $phase; chord = $chord; text = Show $got[0]; records = @($got | Select-Object -Skip 1) })
}
function Phase($name, $vt, $before, $after, $keys) {
    [Keys]::Mode($true)
    [Keys]::Write($before)
    Ask "$name flags" "`e[?u"
    [Keys]::Mode($vt)
    try { foreach ($chord in $keys) { Press $name $chord } }
    finally { [Keys]::Mode($true); [Keys]::Write($after) }
}
function NumLock { [Keys]::Press(0x90, 0x45, $true, $false, $false, $false); Start-Sleep -Milliseconds 200 }

$toggled = $false
[Keys]::Open("climon2-keys-$PID")
try {
    [Keys]::Write("Waiting for this window to be in front. Please do not touch the keyboard.`r`n")
    $until = (Get-Date).AddMinutes(2)
    while (-not [Keys]::InFront()) {
        if ((Get-Date) -gt $until) { throw 'this window never came to the front' }
        Start-Sleep -Milliseconds 200
    }
    Start-Sleep -Milliseconds 500
    $terminal = Get-Process WindowsTerminal -ErrorAction SilentlyContinue | Select-Object -First 1
    Save ([ordered]@{
        started = (Get-Date).ToUniversalTime().ToString('s') + 'Z'
        windows = [Environment]::OSVersion.Version.ToString()
        terminal = $terminal.MainModule.FileVersionInfo.ProductVersion
        terminalPath = Split-Path -Leaf (Split-Path $terminal.Path)
        layout = [Keys]::LayoutName()
        numLock = [Keys]::NumLock()
    })
    Ask 'primary DA' "`e[c"
    Ask 'win32-input-mode (DECRQM 9001)' "`e[?9001`$p"
    Phase 'plain vt' $true '' '' $chords
    Phase 'plain records' $false '' '' $chords
    Phase 'kitty vt' $true "`e[>1u" "`e[<u" $chords
    Phase 'kitty records' $false "`e[>1u" "`e[<u" $chords
    Phase 'kitty vt application-cursor' $true "`e[>1u`e[?1h" "`e[?1l`e[<u" @('Up', 'Left', 'Home', 'End', 'Ctrl+Up', 'F1')
    NumLock; $toggled = $true
    Save ([ordered]@{ numLock = [Keys]::NumLock() })
    Phase 'kitty vt other num lock' $true "`e[>1u" "`e[<u" $chords
    Save ([ordered]@{ finished = $true })
} catch {
    Save ([ordered]@{ error = "$_" })
    throw
} finally {
    if ($toggled -and [Keys]::InFront()) { NumLock }
    [Keys]::Close()
    New-Item -ItemType File -Force (Join-Path $Out 'done') | Out-Null
}
