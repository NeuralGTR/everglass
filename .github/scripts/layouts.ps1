# Moves the mouse to the button for maximizing that Everglass draws on Windows, and presses it. Usage: layouts.ps1 path\to\layouts.exe
param([string]$app)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic;
public static class Desk {
  public struct P { public int X, Y; }
  public struct R { public int L, T, Rr, B; }
  public delegate bool Each(IntPtr w, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr w, ref P p);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr w, out R r);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr w, uint m, IntPtr a, IntPtr b);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int n);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr w);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassNameW(IntPtr w, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr w);
  [DllImport("gdi32.dll")] public static extern uint GetPixel(IntPtr d, int x, int y);
  public static void Move(int x, int y) {
    int w = GetSystemMetrics(0), h = GetSystemMetrics(1);
    mouse_event(0x8001, (x * 65536 + w / 2) / w, (y * 65536 + h / 2) / h, 0, IntPtr.Zero);
  }
  public static string Classes() {
    var all = new List<string>();
    EnumWindows((w, l) => { if (IsWindowVisible(w)) { var s = new StringBuilder(200); GetClassNameW(w, s, 200); all.Add(s.ToString()); } return true; }, IntPtr.Zero);
    return string.Join(" ", all);
  }
}
'@
[void][Desk]::SetProcessDPIAware()
$said = [IO.Path]::GetTempFileName()
$p = Start-Process $app -RedirectStandardOutput $said -PassThru
$screen = [Desk]::GetDC([IntPtr]::Zero)
function Fail($why) { Write-Output "It doesn't work: $why"; Get-Content $said; if (!$p.HasExited) { $p.Kill() }; exit 1 }
function Until($why, $so) {
  for ($n = 0; $n -lt 60; $n++) { if (& $so) { return }; Start-Sleep -Milliseconds 100 }
  Fail $why
}
$script:w = [IntPtr]::Zero
Until 'there is no window' { $script:w = [Desk]::FindWindowW([NullString]::Value, 'Layouts'); $script:w -ne [IntPtr]::Zero -and (Get-Content $said) -contains 'maximized false' }
Start-Sleep 1
[void][Desk]::SetForegroundWindow($w)
$at = New-Object Desk+P; [void][Desk]::ClientToScreen($w, [ref]$at)
$in = New-Object Desk+R; [void][Desk]::GetClientRect($w, [ref]$in)
$one = 46 * ($in.Rr / 500)
$x = [int]($at.X + $in.Rr - 1.5 * $one); $y = [int]($at.Y + 24)
function Hit($x, $y) { [int][Desk]::SendMessageW($w, 0x84, [IntPtr]::Zero, [IntPtr](($y -shl 16) -bor ($x -band 0xffff))) }
$color = { [Desk]::GetPixel($screen, [int]($x - $one / 2 + 4), $at.Y + 40) }
"The window is at $($at.X) $($at.Y), $($in.Rr) wide"
if ((Hit $x $y) -ne 9) { Fail "Windows is told $(Hit $x $y) for the button" }
if ((Hit ([int]($x - $one)) $y) -ne 1) { Fail 'the button beside it is taken for the same' }
[Desk]::Move($at.X + 100, $at.Y + 200); Start-Sleep -Milliseconds 500
$plain = & $color
$before = [Desk]::Classes()
[Desk]::Move($x, $y)
Until 'the button does not light up' { (& $color) -ne $plain }
Start-Sleep 2
"New windows while the mouse rests: $(($([Desk]::Classes()) -split ' ' | Where-Object { $before -split ' ' -notcontains $_ }) -join ' ')"
if ((& $color) -eq $plain) { Fail 'the button goes dark while the mouse rests on it' }
[Desk]::Move($at.X + 100, $at.Y - 60)
Until 'the button stays lit after the mouse left' { (& $color) -eq $plain }
[Desk]::Move($x, $y); Start-Sleep -Milliseconds 300
[Desk]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 100
[Desk]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
Until 'a press does nothing' { (Get-Content $said) -contains 'maximized true' }
'The button for maximizing works.'
$p.Kill()
