# Installs GFiles' test package for the Microsoft Store and tries what a package does otherwise than the setup: where its
# files go, its startup tasks and Win+E. Then it takes it off again. For a machine that is thrown away, as it turns on
# Developer Mode and presses keys: CI runs it (.github/workflows/ci.yml).
#
# Usage: powershell -File scripts/test-msix.ps1     (Windows PowerShell, whose Appx commands it needs; after a release build)
param([switch]$Here)
$ErrorActionPreference = 'Stop'
if (-not $env:CI -and -not $Here) { throw 'This is for CI. -Here runs it on this PC, where it turns on Developer Mode.' }

$root = Split-Path $PSScriptRoot
$script:failed = 0
function Assert([string]$What, [bool]$Holds) {
    if ($Holds) { Write-Host "  ok      $What" } else { Write-Host "  FAILED  $What"; $script:failed++ }
}
# Waits until it is so, for half a minute at most.
function Wait-Until([scriptblock]$So) {
    foreach ($i in 1..120) {
        if (& $So) { return $true }
        Start-Sleep -Milliseconds 250
    }
    $false
}
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text; using System.Collections.Generic;
public static class Native {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern int GetPackageFamilyName(IntPtr process, ref uint length, StringBuilder name);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern int GetApplicationUserModelId(IntPtr process, ref uint length, StringBuilder name);
    [DllImport("user32.dll")] static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    delegate bool Each(IntPtr window, IntPtr with);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr with);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder name, int length);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    public static string Family(IntPtr process) {
        uint length = 256; var name = new StringBuilder(256);
        return GetPackageFamilyName(process, ref length, name) == 0 ? name.ToString() : "";
    }
    public static string App(IntPtr process) {
        uint length = 256; var name = new StringBuilder(256);
        return GetApplicationUserModelId(process, ref length, name) == 0 ? name.ToString() : "";
    }
    public static void WinE() {
        keybd_event(0x5B, 0, 0, UIntPtr.Zero); keybd_event(0x45, 0, 0, UIntPtr.Zero);
        keybd_event(0x45, 0, 2, UIntPtr.Zero); keybd_event(0x5B, 0, 2, UIntPtr.Zero);
    }
    public static int Windows(string kind) {
        int count = 0;
        EnumWindows((window, with) => { var name = new StringBuilder(200); GetClassName(window, name, 200); if (IsWindowVisible(window) && name.ToString() == kind) count++; return true; }, IntPtr.Zero);
        return count;
    }
    public static bool HasWindow(uint wanted) {
        bool found = false;
        EnumWindows((window, with) => { uint process; GetWindowThreadProcessId(window, out process); if (process == wanted && IsWindowVisible(window)) found = true; return true; }, IntPtr.Zero);
        return found;
    }
}
'@
# Windows PowerShell gives a single process no Count: put @() around these to count them.
function Get-Running([string]$With = '*') {
    @(Get-CimInstance Win32_Process -Filter "Name = 'GFiles.exe'" | Where-Object CommandLine -Like $With)
}
function Get-Shown { @(Get-Running | Where-Object { [Native]::HasWindow($_.ProcessId) }) }

$unlock = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock'
New-Item $unlock -Force | Out-Null
Set-ItemProperty $unlock AllowDevelopmentWithoutDevLicense 1 -Type DWord

Write-Host 'Packing and installing'
node (Join-Path $root 'scripts/msix.mjs') --no-build --try
if ($LASTEXITCODE) { throw 'the test package was not installed' }
$package = Get-AppxPackage -Name GFiles.Test
$family = $package.PackageFamilyName
Assert "it is there: $family $($package.Version)" ([bool]$family)

# Runs a command as the package would.
function Invoke-Inside([string]$Command, [string]$Arguments) {
    Invoke-CommandInDesktopPackage -PackageFamilyName $family -AppId GFiles -Command $Command -Args $Arguments -PreventBreakaway
}
$work = Join-Path $env:RUNNER_TEMP 'msix'
if (-not $env:RUNNER_TEMP) { $work = Join-Path $env:TEMP 'gfiles-msix' }
New-Item -ItemType Directory $work -Force | Out-Null

Write-Host "`nWhere its files go"
# README.md beside the manifest and the description in the Store say this to people.
$cache = Join-Path $env:LOCALAPPDATA "Packages\$family\LocalCache"
$folder = Join-Path $env:APPDATA 'gfiles-msix-test'
New-Item -ItemType Directory $folder -Force | Out-Null
Set-Content (Join-Path $folder 'old.txt') 'before'
$temp = Join-Path $env:TEMP 'gfiles-msix-test.txt'
$new = Join-Path $env:APPDATA 'gfiles-msix-test.txt'
Invoke-Inside 'cmd.exe' "/c echo there> `"$folder\new.txt`" & mkdir `"$folder\new`" & echo after> `"$folder\old.txt`" & echo there> `"$temp`" & echo there> `"$new`""
Assert 'a new file directly in AppData is in the folder of the package' (Wait-Until { Test-Path -LiteralPath (Join-Path $cache 'Roaming\gfiles-msix-test.txt') })
Assert 'and only there' (-not (Test-Path -LiteralPath $new))
Assert 'one in a folder there is for everyone' (Test-Path -LiteralPath (Join-Path $folder 'new.txt'))
Assert 'so is a new folder' (Test-Path -LiteralPath (Join-Path $folder 'new'))
Assert 'and what it changes' ((Get-Content (Join-Path $folder 'old.txt')) -like 'after*')
Assert 'and a file for other programs in the temp folder' (Test-Path -LiteralPath $temp)
Remove-Item -LiteralPath $folder, $temp -Recurse -ErrorAction SilentlyContinue
Invoke-Inside 'reg.exe' 'add HKCU\Software\GFilesMsixTest /v In /d package /f'
Start-Sleep 2
Assert 'what it writes to the registry stays its own' (-not (Test-Path 'HKCU:\Software\GFilesMsixTest'))

Write-Host "`nIts startup tasks"
$tasks = Join-Path $work 'tasks.ps1'
$said = Join-Path $work 'tasks.txt'
Remove-Item $said -ErrorAction SilentlyContinue
@"
`$ErrorActionPreference = 'Stop'
try {
    Add-Type -AssemblyName System.Runtime.WindowsRuntime
    `$null = [Windows.ApplicationModel.StartupTask, Windows.ApplicationModel, ContentType = WindowsRuntime]
    `$wait = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { `$_.Name -eq 'AsTask' -and `$_.IsGenericMethod -and `$_.GetParameters().Count -eq 1 -and `$_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation``1' } | Select-Object -First 1
    `$lines = foreach (`$id in 'GlintTray', 'GFilesWinE') {
        `$task = `$wait.MakeGenericMethod([Windows.ApplicationModel.StartupTask]).Invoke(`$null, @([Windows.ApplicationModel.StartupTask]::GetAsync(`$id))).GetAwaiter().GetResult()
        `$before = `$task.State
        `$after = `$wait.MakeGenericMethod([Windows.ApplicationModel.StartupTaskState]).Invoke(`$null, @(`$task.RequestEnableAsync())).GetAwaiter().GetResult()
        "`$id `$before `$after"
    }
} catch { `$lines = "`$_" }
Set-Content '$said' `$lines
"@ | Set-Content $tasks -Encoding ASCII
Invoke-Inside 'powershell.exe' "-NoProfile -ExecutionPolicy Bypass -File `"$tasks`""
$null = Wait-Until { Test-Path $said }
Start-Sleep 1
$lines = @(Get-Content $said -ErrorAction SilentlyContinue)
Write-Host "  $($lines -join "`n  ")"
Assert 'starting with Windows is off, and can be turned on' ($lines -contains 'GlintTray Disabled Enabled')
Assert 'so is the helper for Win+E' ($lines -contains 'GFilesWinE Disabled Enabled')

Write-Host "`nWin+E, with no GFiles running"
# What the switch in the settings writes (fg-shell's win_e.rs), in the package's own registry.
$value = '\"GFiles.exe\" --win-e-helper'
Invoke-Inside 'reg.exe' "add HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v `"GFiles Win+E`" /d `"$value`" /f"
Start-Sleep 2
$exe = Join-Path $package.InstallLocation 'GFiles.exe'
Invoke-Inside $exe '--win-e-helper'
Assert 'the helper waits' (Wait-Until { @(Get-Running '*--win-e-helper*').Count -eq 1 })
Start-Sleep 3
Assert 'and goes on waiting' (@(Get-Running '*--win-e-helper*').Count -eq 1)
Assert 'without a window' (@(Get-Shown).Count -eq 0)
$explorers = [Native]::Windows('CabinetWClass')
[Native]::WinE()
Assert 'a window of GFiles opens' (Wait-Until { @(Get-Shown).Count -eq 1 })
Assert 'and none of File Explorer' ([Native]::Windows('CabinetWClass') -eq $explorers)
$shown = Get-Shown | Select-Object -First 1
if ($shown) {
    Assert 'it runs in the package' ([Native]::Family((Get-Process -Id $shown.ProcessId).Handle) -eq $family)
}
Assert 'its settings are kept' (Wait-Until { "$cache\Roaming", $env:APPDATA | Where-Object { Test-Path (Join-Path $_ 'dev.musiker15.gfiles') } })
if ($script:failed) { Get-Running | ForEach-Object { Write-Host "  runs: $($_.CommandLine)" } }
Invoke-Inside 'reg.exe' 'delete HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v "GFiles Win+E" /f'
Assert 'the helper ends once it is turned off' (Wait-Until { @(Get-Running '*--win-e-helper*').Count -eq 0 })

Write-Host "`nThe command for the terminal"
Get-Running | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
$aliases = Join-Path $env:LOCALAPPDATA "Microsoft\WindowsApps\$family"
$command = Join-Path $aliases 'gfiles.exe'
$version = & $command --version
Assert "it says its version: $version" ($LASTEXITCODE -eq 0 -and $version -like 'GFiles *')
Assert 'nothing runs' ((& $command state) -eq "GFiles isn't running")
# From a folder with files in it, the way a terminal has it.
Push-Location $root
& $command select README.md LICENSE
Assert 'it starts GFiles' ($LASTEXITCODE -eq 0)
Pop-Location
Assert 'a window of GFiles opens' (Wait-Until { @(Get-Shown).Count -eq 1 })
$script:state = $null
Assert 'with the two files selected' (Wait-Until {
    $script:state = & $command state --json | Out-String | ConvertFrom-Json
    @($script:state.windows.panes.tabs | Where-Object { $_.active -and @($_.selected).Count -eq 2 }).Count -eq 1
})
if ($script:failed) { Write-Host ($script:state | ConvertTo-Json -Depth 8) }
# The app has to be the one from the Start menu to Windows, not the command, whose name and picture it would get.
$shown = Get-Shown | Select-Object -First 1
if ($shown) {
    $id = [Native]::App((Get-Process -Id $shown.ProcessId).Handle)
    Assert "to Windows it is the app: $id" ($id -eq "$family!GFiles")
}

Write-Host "`nTaking it off"
Get-Running | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
node (Join-Path $root 'scripts/msix.mjs') --untry
Assert 'the package is gone' (-not (Get-AppxPackage -Name GFiles.Test))
Assert 'and what Windows kept for it' (Wait-Until { -not (Test-Path -LiteralPath $cache) })
Assert 'and nothing of it starts with Windows' (-not (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run').PSObject.Properties['GFiles Win+E'])

if ($script:failed) { Write-Host "`n$script:failed failed"; exit 1 }
Write-Host "`nAll of it holds"
