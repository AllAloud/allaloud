# Runtime architecture and desktop identity; do not trust runner labels or PE files alone.
if (-not ('AllAloudLabEnvironment' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
public static class AllAloudLabEnvironment {
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool IsWow64Process2(IntPtr process, out ushort processMachine, out ushort nativeMachine);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll", SetLastError=true)] static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
    [DllImport("user32.dll", SetLastError=true)] static extern bool CloseDesktop(IntPtr handle);
    [DllImport("user32.dll", SetLastError=true)] static extern IntPtr GetThreadDesktop(uint id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool GetUserObjectInformation(IntPtr h, int index, StringBuilder buffer, int length, out int needed);
    public static ushort[] Machines(uint pid) {
        IntPtr h = OpenProcess(0x1000, false, pid);
        if (h == IntPtr.Zero) throw new Win32Exception();
        try {
            ushort process, native;
            if (!IsWow64Process2(h, out process, out native)) throw new Win32Exception();
            return new ushort[] {process, native};
        } finally { CloseHandle(h); }
    }
    static string DesktopName(IntPtr h) {
        if (h == IntPtr.Zero) throw new Win32Exception();
        StringBuilder name = new StringBuilder(256);
        int needed;
        if (!GetUserObjectInformation(h, 2, name, name.Capacity * 2, out needed)) throw new Win32Exception();
        return name.ToString();
    }
    public static string[] Desktops() {
        IntPtr input = OpenInputDesktop(0, false, 0x0001);
        if (input == IntPtr.Zero) throw new Win32Exception();
        try { return new string[] {DesktopName(input), DesktopName(GetThreadDesktop(GetCurrentThreadId()))}; }
        finally { CloseDesktop(input); }
    }
}
'@
}
function Write-LabProcessArchitecture([string]$Role,[int]$ProcessId,[string]$Path) {
    $m = [AllAloudLabEnvironment]::Machines([uint32]$ProcessId)
    $proc = Get-Process -Id $ProcessId -ErrorAction Stop
    $record = @{
        role=$Role; pid=$ProcessId; session=$proc.SessionId
        process_machine=[int]$m[0]; native_machine=[int]$m[1]
        effective_machine=if ($m[0] -eq 0) {[int]$m[1]} else {[int]$m[0]}
        emulated=($m[0] -ne 0)
        qpc_ticks=[Diagnostics.Stopwatch]::GetTimestamp()
    }
    $record | ConvertTo-Json -Compress | Add-Content -Encoding utf8 $Path
    return $record
}
function Write-LabEnvironment([string]$Path) {
    $desktop = [AllAloudLabEnvironment]::Desktops()
    $os = Get-CimInstance Win32_OperatingSystem
    $m = [AllAloudLabEnvironment]::Machines([uint32]$PID)
    $r = @{
        os_build=$os.BuildNumber; os_version=$os.Version; native_machine=[int]$m[1]
        shell_machine=[int]$m[0]; input_desktop=$desktop[0]; thread_desktop=$desktop[1]
        session=(Get-Process -Id $PID).SessionId; interactive=[Environment]::UserInteractive
        qpc_frequency=[Diagnostics.Stopwatch]::Frequency
    }
    $r | ConvertTo-Json | Set-Content -Encoding utf8 $Path
    if ($desktop[0] -ne $desktop[1] -or $desktop[0] -ne 'Default' -or !$r.interactive -or $r.session -eq 0) {
        throw 'Native input desktop readiness not established'
    }
}
