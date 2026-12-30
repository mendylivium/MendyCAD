# Opens Mendy CAD, minimizes it on the start page and brings it back, as a
# person does. For the release workflow, with DirectX 12 drawn by the
# processor: the machines there have no graphics card.
param([string]$Program)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    delegate bool Each(IntPtr window, IntPtr more);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr more);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int most);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    static string Title(IntPtr w) { var t = new StringBuilder(200); GetWindowText(w, t, 200); return t.ToString(); }
    public static string About(IntPtr w) {
        Rect r; GetWindowRect(w, out r);
        return w + " '" + Title(w) + "' visible " + IsWindowVisible(w) + ", minimized " + IsIconic(w) + ", " + (r.R - r.L) + " x " + (r.B - r.T) + " at " + r.L + ", " + r.T;
    }
    public static List<IntPtr> Of(int process) {
        var all = new List<IntPtr>();
        EnumWindows((w, m) => { uint p; GetWindowThreadProcessId(w, out p); if (p == process) all.Add(w); return true; }, IntPtr.Zero);
        return all;
    }
    // The program's own window, by its title.
    public static IntPtr Main(int process) {
        foreach (var w in Of(process)) if (IsWindowVisible(w) && Title(w).Contains("Mendy CAD")) return w;
        return IntPtr.Zero;
    }
}
'@

$env:WGPU_BACKEND = 'dx12'
$env:WGPU_FORCE_FALLBACK_ADAPTER = '1'
$log = Join-Path $env:TEMP 'window-test.txt'
$p = Start-Process -PassThru -FilePath $Program -RedirectStandardError $log -RedirectStandardOutput "$log.out"
$null = $p.Handle
function Tell { Get-Content $log, "$log.out" -ErrorAction SilentlyContinue | Where-Object { $_ -notmatch 'CommandQueue' } | Select-Object -Last 40; [Win]::Of($p.Id) | ForEach-Object { [Win]::About($_) } }
function Still([string]$when) {
    if ($p.HasExited) {
        Tell | Out-Host
        throw "It ended $when, with code 0x$('{0:x8}' -f $p.ExitCode)."
    }
}
# Asks as the taskbar does, and waits until it is so.
function Ask([int]$command, [bool]$small, [string]$when) {
    [Win]::PostMessage($window, 0x112, [IntPtr]$command, [IntPtr]::Zero) | Out-Null
    foreach ($i in 1..40) {
        Start-Sleep -Milliseconds 500
        Still $when
        if ([Win]::IsIconic($window) -eq $small) { break }
    }
    if ([Win]::IsIconic($window) -ne $small) { Tell | Out-Host; throw "Nothing came of it $when." }
    Start-Sleep 4
    Still $when
    [Win]::About($window) | Out-Host
    if ([Win]::IsIconic($window) -ne $small) { throw "It did not stay so $when." }
}
# The splash, then the start page.
foreach ($i in 1..40) { Start-Sleep 1; Still 'as it started' }
$window = [Win]::Main($p.Id)
if ($window -eq [IntPtr]::Zero) { Tell | Out-Host; throw 'It has no window.' }
[Win]::About($window) | Out-Host
foreach ($round in 1..3) {
    Ask 0xF020 $true "when it was minimized ($round)"
    Ask 0xF120 $false "when it came back ($round)"
}
Stop-Process -Id $p.Id
'It was minimized three times on the start page and came back.'
