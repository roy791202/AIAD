# Answers the folder dialog of one process by window messages: no keyboard, no mouse, no
# screen coordinates. Used by native_cdp_wizard_verify.cjs.
param(
    [Parameter(Mandatory)][uint32]$AppPid,
    [string]$Folder,
    [switch]$Cancel
)
$ErrorActionPreference = 'Stop'
if (-not $Cancel -and -not $Folder) { 'needs -Folder or -Cancel'; exit 2 }

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class FolderDialog {
    delegate bool Visit(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Visit visit, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int size);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr w, string text);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);

    static string ClassOf(IntPtr window) {
        var name = new StringBuilder(200);
        GetClassName(window, name, 200);
        return name.ToString();
    }

    static IntPtr Child(IntPtr dialog, string kind, int id) {
        IntPtr found = IntPtr.Zero;
        EnumChildWindows(dialog, (window, data) => {
            if (ClassOf(window) != kind || GetDlgCtrlID(window) != id) return true;
            found = window;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    /// The visible dialog of the process, or zero.
    public static IntPtr Of(uint app) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, data) => {
            uint pid;
            GetWindowThreadProcessId(window, out pid);
            if (pid != app || !IsWindowVisible(window) || ClassOf(window) != "#32770") return true;
            found = window;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    const uint SetText = 0x000C, Click = 0x00F5;

    public static void Write(IntPtr dialog, string folder) {
        SendMessage(Child(dialog, "Edit", 1152), SetText, IntPtr.Zero, folder);
    }

    /// 1: choose the folder, 2: cancel.
    public static void Press(IntPtr dialog, int button) {
        PostMessage(Child(dialog, "Button", button), Click, IntPtr.Zero, IntPtr.Zero);
    }
}
'@

$none = [IntPtr]::Zero
$dialog = $none
for ($i = 0; $i -lt 80 -and $dialog -eq $none; $i++) {
    Start-Sleep -Milliseconds 250
    $dialog = [FolderDialog]::Of($AppPid)
}
if ($dialog -eq $none) { 'no dialog'; exit 1 }
# The first answer may go to a folder of the dialog that is still loading.
for ($i = 0; $i -lt 5; $i++) {
    Start-Sleep -Milliseconds 1200
    if ([FolderDialog]::Of($AppPid) -ne $dialog) { 'answered'; exit 0 }
    if (-not $Cancel) { [FolderDialog]::Write($dialog, $Folder) }
    [FolderDialog]::Press($dialog, $(if ($Cancel) { 2 } else { 1 }))
}
Start-Sleep -Milliseconds 1200
if ([FolderDialog]::Of($AppPid) -ne $dialog) { 'answered'; exit 0 }
'the dialog is still open'
exit 1
