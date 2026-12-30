# Opens Mendy CAD, minimizes it on the start page and brings it back, as a
# person does. For the release workflow, with DirectX 12 drawn by the
# processor: the machines there have no graphics card.
param([string]$Program)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Win {
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int how);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
}
'@

$env:WGPU_BACKEND = 'dx12'
$env:WGPU_FORCE_FALLBACK_ADAPTER = '1'
$log = Join-Path $env:TEMP 'window-test.txt'
$p = Start-Process -PassThru -FilePath $Program -RedirectStandardError $log -RedirectStandardOutput "$log.out"
$null = $p.Handle
function Still([string]$when) {
    $p.Refresh()
    if ($p.HasExited) {
        Get-Content $log, "$log.out" -ErrorAction SilentlyContinue | Select-Object -Last 40
        throw "It ended $when, with code 0x$('{0:x8}' -f $p.ExitCode)."
    }
}
# The splash, then the start page.
foreach ($i in 1..60) { Start-Sleep 1; Still 'as it started'; if ($p.MainWindowHandle -ne [IntPtr]::Zero) { break } }
if ($p.MainWindowHandle -eq [IntPtr]::Zero) { throw 'It has no window.' }
Start-Sleep 25
Still 'on the start page'
$window = $p.MainWindowHandle
foreach ($round in 1..3) {
    # 6: minimize, 9: restore.
    [Win]::ShowWindow($window, 6) | Out-Null
    Start-Sleep 4
    Still "when it was minimized ($round)"
    if (-not [Win]::IsIconic($window)) { throw 'It was not minimized.' }
    [Win]::ShowWindow($window, 9) | Out-Null
    Start-Sleep 3
    Still "when it came back ($round)"
    if ([Win]::IsIconic($window)) { throw 'It did not come back.' }
}
Stop-Process -Id $p.Id
'It was minimized three times on the start page and came back.'
