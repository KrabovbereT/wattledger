param([int]$Pid2)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public struct RECT { public int Left, Top, Right, Bottom; }
public class Win32 {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
}
"@
$proc = Get-Process -Id $Pid2
$h = $proc.MainWindowHandle
Write-Host "handle: $h visible: $([Win32]::IsWindowVisible($h)) iconic: $([Win32]::IsIconic($h))"
$r = New-Object RECT
$ok = [Win32]::GetWindowRect($h, [ref]$r)
Write-Host "getrect ok: $ok L=$($r.Left) T=$($r.Top) R=$($r.Right) B=$($r.Bottom)"
