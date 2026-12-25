param([int]$X, [int]$Y)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class U32 {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, uint dwData, System.UIntPtr dwExtra);
}
"@
[U32]::SetCursorPos($X, $Y)
Start-Sleep -Milliseconds 200
# LEFT_DOWN(0x02) + LEFT_UP(0x04)
[U32]::mouse_event(0x02, 0, 0, 0, [System.UIntPtr]::Zero)
Start-Sleep -Milliseconds 60
[U32]::mouse_event(0x04, 0, 0, 0, [System.UIntPtr]::Zero)
Write-Host "clicked at $X $Y"
