# Installs Mendy CAD with this setup, asks Windows for the thumbnail of a file
# of ours as Explorer does, and takes it off again. For the release workflow,
# which runs as an administrator, as everything does where User Account Control
# is off: Windows gives such a program no extension that only one user has, so
# the setup installs it for all. That is tried first; then a user is made, who
# has no such rights, and it is all done once more as that one.
param([string]$Setup, [string]$Log, [switch]$Admin)
$ErrorActionPreference = 'Stop'

if (-not $Log) {
    $own = Join-Path $env:TEMP 'thumbnail-admin.txt'
    & $PSCommandPath -Setup $Setup -Log $own -Admin
    Get-Content $own
    if (-not (Select-String -Quiet -Path $own -Pattern '^DONE')) { throw 'No thumbnails as an administrator.' }

    $at = Join-Path $env:PUBLIC 'thumbnail-test'
    New-Item -ItemType Directory -Force -Path $at | Out-Null
    icacls $at /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null
    Copy-Item $Setup "$at\setup.exe"
    Copy-Item $PSCommandPath "$at\test.ps1"
    $word = "Aa1!$([Guid]::NewGuid())"
    net user thumbs $word /add /y | Out-Null
    $who = [pscredential]::new('thumbs', (ConvertTo-SecureString $word -AsPlainText -Force))
    Start-Process -Credential $who -LoadUserProfile -WorkingDirectory $at -FilePath powershell.exe -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "$at\test.ps1", '-Setup', "$at\setup.exe", '-Log', "$at\log.txt"
    foreach ($i in 1..240) {
        Start-Sleep 1
        if ((Test-Path "$at\log.txt") -and (Select-String -Quiet -Path "$at\log.txt" -Pattern '^(DONE|FAILED)')) { break }
    }
    if (Test-Path "$at\log.txt") { Get-Content "$at\log.txt" }
    if (-not (Select-String -Quiet -Path "$at\log.txt" -Pattern '^DONE')) { throw 'No thumbnails.' }
    exit
}

try {
    Set-Content $Log "As $(whoami)"
    if (-not $Admin) {
        # (It was started with the folders of the administrator.)
        $own = Join-Path (Split-Path $env:PUBLIC) 'thumbs'
        $env:USERPROFILE = $own; $env:APPDATA = "$own\AppData\Roaming"; $env:LOCALAPPDATA = "$own\AppData\Local"; $env:TEMP = $env:TMP = "$own\AppData\Local\Temp"
        New-Item -ItemType Directory -Force -Path $env:TEMP, $env:APPDATA | Out-Null
    }
    $dir = Join-Path $env:LOCALAPPDATA 'Programs\Mendy CAD'
    $class = 'HKCU:\Software\Classes\CLSID\{3e83f000-2caf-4d5c-afa5-aff6816f434a}'
    $all = $class -replace '^HKCU', 'HKLM'
    Start-Process -Wait -FilePath $Setup -ArgumentList '/S', "/D=$dir"
    if (-not (Test-Path (Get-ItemProperty "$class\InprocServer32").'(default)')) { throw 'The library was not installed.' }
    if ((Test-Path $all) -ne [bool]$Admin) { throw "Installed for all users: $(Test-Path $all)." }

    Add-Type -AssemblyName System.Drawing
    Add-Type -TypeDefinition @'
    using System;
    using System.Runtime.InteropServices;
    public static class Shell {
        [StructLayout(LayoutKind.Sequential)] public struct Size { public int cx, cy; }
        [ComImport, Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IShellItemImageFactory { [PreserveSig] int GetImage(Size size, int flags, out IntPtr bitmap); }
        [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
        static extern void SHCreateItemFromParsingName(string path, IntPtr context, [MarshalAs(UnmanagedType.LPStruct)] Guid kind, [MarshalAs(UnmanagedType.Interface)] out IShellItemImageFactory item);
        // SIIGBF_THUMBNAILONLY: no icon instead of it.
        public static IntPtr Thumbnail(string path, int size) {
            IShellItemImageFactory item;
            SHCreateItemFromParsingName(path, IntPtr.Zero, typeof(IShellItemImageFactory).GUID, out item);
            IntPtr bitmap;
            int r = item.GetImage(new Size { cx = size, cy = size }, 0x8, out bitmap);
            if (r != 0) Marshal.ThrowExceptionForHR(r);
            return bitmap;
        }
    }
'@

    # A picture red on the left and blue on the right, in a file as we save it.
    $b = New-Object System.Drawing.Bitmap 256, 256
    $g = [System.Drawing.Graphics]::FromImage($b)
    $g.Clear([System.Drawing.Color]::Red)
    $g.FillRectangle([System.Drawing.Brushes]::Blue, 128, 0, 128, 256)
    $m = New-Object System.IO.MemoryStream
    $b.Save($m, [System.Drawing.Imaging.ImageFormat]::Png)
    $png = [Convert]::ToBase64String($m.ToArray())
    foreach ($ext in 'mcpart', 'mcasm', 'mcdrw', 'mendy', 'mendyasm', 'mendydrw') {
        $file = Join-Path $env:TEMP "thumbnail-test.$ext"
        [IO.File]::WriteAllText($file, "{`n  `"preview`": `"$png`",`n  `"name`": `"Test`"`n}")
        foreach ($size in 256, 96) {
            $t = [System.Drawing.Image]::FromHbitmap([Shell]::Thumbnail($file, $size))
            $l = $t.GetPixel([int]($t.Width * 0.25), [int]($t.Height / 2)); $r = $t.GetPixel([int]($t.Width * 0.75), [int]($t.Height / 2))
            Add-Content $Log "$ext at ${size}: $($t.Width) x $($t.Height), left $l, right $r"
            if ($l.R -lt 200 -or $l.B -gt 60 -or $r.B -lt 200 -or $r.R -gt 60) { throw "The thumbnail of a .$ext file is not its picture." }
        }
    }

    # Installed over itself while Windows may have it loaded, as an update is.
    Start-Process -Wait -FilePath $Setup -ArgumentList '/S', "/D=$dir"
    if (-not (Test-Path (Get-ItemProperty "$class\InprocServer32").'(default)')) { throw 'The library is gone after installing again.' }
    Start-Process -Wait -FilePath "$dir\uninstall.exe" -ArgumentList '/S', "_?=$dir"
    if ((Test-Path $class) -or (Test-Path $all)) { throw 'Its class is still registered.' }
    if ((Test-Path 'HKLM:\Software\Classes\.mcpart') -or (Test-Path 'HKCU:\Software\Classes\.mcpart')) { throw 'The file type is still registered.' }
    if (Test-Path 'HKLM:\Software\Classes\.mendy') { throw 'The file type is still registered for all users.' }
    if (Test-Path 'HKCU:\Software\Classes\.mendy') { throw 'The file type is still registered.' }
    Add-Content $Log 'DONE: thumbnails work.'
} catch {
    Add-Content $Log "FAILED: $_"
}
