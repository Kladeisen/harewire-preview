# Starts harewire in this (hidden) console, waits until the file $Sign is there, and presses Ctrl+C.
# Node cannot do that on Windows: its kill() ends a program without asking it.
param([string]$Exe, [string]$Dir, [string]$Sign, [int]$Seconds = 30)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Lab -Name Console -MemberDefinition @'
[DllImport("kernel32.dll")] public static extern bool GenerateConsoleCtrlEvent(uint what, uint group);
[DllImport("kernel32.dll")] public static extern bool SetConsoleCtrlHandler(IntPtr handler, bool ignore);
'@
$start = New-Object Diagnostics.ProcessStartInfo $Exe, $env:LAB_LINE
$start.WorkingDirectory = $Dir
$start.UseShellExecute = $false
$start.RedirectStandardOutput = $true
$start.RedirectStandardError = $true
$p = [Diagnostics.Process]::Start($start)
$out = $p.StandardOutput.ReadToEndAsync()
$err = $p.StandardError.ReadToEndAsync()
$end = (Get-Date).AddSeconds($Seconds)
while (-not (Test-Path -LiteralPath $Sign) -and (Get-Date) -lt $end -and -not $p.HasExited) { Start-Sleep -Milliseconds 20 }
# Only now, or harewire would have inherited it and be deaf to Ctrl+C itself.
[void][Lab.Console]::SetConsoleCtrlHandler([IntPtr]::Zero, $true)
$pressed = [Diagnostics.Stopwatch]::StartNew()
[void][Lab.Console]::GenerateConsoleCtrlEvent(0, 0)
if (-not $p.WaitForExit($Seconds * 1000)) { $p.Kill(); Write-Output 'did not stop'; exit 1 }
$pressed.Stop()
$p.WaitForExit()
Write-Output "exit $($p.ExitCode)"
Write-Output "after $($pressed.ElapsedMilliseconds) ms"
Write-Output $out.Result
Write-Output $err.Result
