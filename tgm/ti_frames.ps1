# Atomic Xbox reports. Each comma separated chord occupies one 60 Hz update.
param([int]$GameId, [string]$Library, [switch]$StayConnected, [string]$StopEvent)
$ErrorActionPreference = 'Stop'
if ((Get-FileHash -LiteralPath $Library).Hash -ne '4458301000B732D115521E99F9936F4EDB70D6CEB3036EF158715E0E6B8902E0') {
    throw 'Expected Nefarius.ViGEm.Client 1.21.256'
}
Add-Type -Path $Library
Add-Type 'using System; using System.Runtime.InteropServices;
public class Foreground {
    // Console.In is synchronized and ReadLineAsync can block the watchdog.
    public static System.Threading.Tasks.Task<string> NextLine() {
        return System.Threading.Tasks.Task.Run<string>(() => Console.ReadLine());
    }
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int key);
}'
$game = $null
if ($StopEvent) {
    $cancel = [Threading.EventWaitHandle]::OpenExisting($StopEvent)
} else {
    $game = Get-Process -Id $GameId
    $window = $game.MainWindowHandle
}
function Clear-Buttons {
    $pad.ResetReport()
    $pad.SubmitReport()
    $script:held = $false
}
function Test-Target {
    if ($StopEvent) {
        if (!$game) { return $false }
        if ($game.HasExited -or [Foreground]::GetAsyncKeyState(123) -lt 0 -or
            [Foreground]::GetForegroundWindow() -ne $window) {
            $null = $cancel.Set()
        }
        if ($cancel.WaitOne(0)) {
            if ($script:held) { Clear-Buttons }
            return $false
        }
        return $true
    }
    if ($game.HasExited -or $game.ProcessName -ne 'tgm4' -or $window -eq [IntPtr]::Zero -or
        [Foreground]::GetAsyncKeyState(123) -lt 0) {
        throw 'TGM4 lost focus or F12'
    }
    if ([Foreground]::GetForegroundWindow() -ne $window) {
        if (!$StayConnected) { throw 'TGM4 lost focus' }
        if ($script:held) {
            $pad.ResetReport()
            $pad.SubmitReport()
            $script:held = $false
        }
        return $false
    }
    return $true
}
$null = Test-Target
$client = [Nefarius.ViGEm.Client.ViGEmClient]::new()
$pad = $client.CreateXbox360Controller()
$button = [Nefarius.ViGEm.Client.Targets.Xbox360.Xbox360Button]
$keys = @{ L=$button::Left; R=$button::Right; A=$button::A; C=$button::B;
           H=$button::Up; S=$button::LeftShoulder; D=$button::Down }
try {
    $pad.Connect()
    $pad.AutoSubmitReport = $false
    Start-Sleep -Milliseconds 2600
    $clock = [Diagnostics.Stopwatch]::StartNew()
    [Console]::WriteLine('ready')
    while ($true) {
        $read = [Foreground]::NextLine()
        while (!$read.Wait(15)) { $null = Test-Target }
        $line = $read.Result
        if ($null -eq $line) { break }
        if ($StopEvent -and $line -match '^bind ([0-9]+)$') {
            Clear-Buttons
            if ($game) { $game.Dispose() }
            $game = $null
            if ($Matches[1] -ne '0') {
                $game = Get-Process -Id ([int]$Matches[1]) -ErrorAction SilentlyContinue
                if (!$game -or $game.ProcessName -ne 'tgm4' -or !$game.MainWindowHandle) {
                    $game = $null
                    [Console]::WriteLine('missing')
                    continue
                }
                $window = $game.MainWindowHandle
            }
            [Console]::WriteLine('ok')
            continue
        }
        $frames = $line.Split(',')
        if ($frames.Count -gt 100) { throw 'overlong batch' }
        $start = $clock.Elapsed.TotalMilliseconds
        $i = 0
        $result = 'ok'
        foreach ($frame in $frames) {
            if (!(Test-Target)) {
                if ($line -ne '-') { $result = 'unfocused' }
                break
            }
            if ($frame -notmatch '^(-|[LRACHSD]{1,3})$') { throw 'bad frame' }
            $pad.ResetReport()
            if ($frame -ne '-') {
                foreach ($k in $frame.ToCharArray()) { $pad.SetButtonState($keys[[string]$k], $true) }
            }
            $pad.SubmitReport()
            $script:held = $frame -ne '-'
            if ($i -eq 0) { $start = $clock.Elapsed.TotalMilliseconds }
            $i++
            if ($i -lt $frames.Count) {
                $until = $start + $i * (1000.0 / 60)
                while ($clock.Elapsed.TotalMilliseconds -lt $until) {
                    if ($until - $clock.Elapsed.TotalMilliseconds -gt 3) { [Threading.Thread]::Sleep(1) }
                    else { [Threading.Thread]::SpinWait(80) }
                }
            }
        }
        [Console]::WriteLine($result)
    }
} finally {
    try { $pad.ResetReport(); $pad.SubmitReport(); $pad.Disconnect() } finally { $client.Dispose() }
}
