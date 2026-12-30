#requires -Version 7
<#
.SYNOPSIS
Installs a built setup for real, brings it up to date, and takes it off again, looking at what each step leaves.

.DESCRIPTION
Only for a PC that is thrown away afterwards: it installs into your account, ends every GFiles and changes what Win+E opens.
CI runs it on its own machine for each pull request (.github/workflows/ci.yml). Elsewhere it wants -OnThisPC.

.PARAMETER Setup
The setup program (scripts/gpui-installer.mjs makes it).

.PARAMETER Before
A setup for x64, for a PC with an ARM processor. Then this looks at one thing only: that one is installed, -Setup is its
update, and the one for x64 goes over it again.

.PARAMETER OnThisPC
Runs it even though this isn't CI.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Setup,
    [string]$Before,
    [switch]$OnThisPC
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not ($env:GITHUB_ACTIONS -or $OnThisPC)) { throw 'This installs GFiles, changes Win+E and takes both off again. Run it in a virtual machine, with -OnThisPC.' }
$Setup = (Resolve-Path -LiteralPath $Setup).Path

$Uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\GFiles'
$App = 'HKCU:\Software\Musiker15\GFiles'
$Run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$HelperValue = 'GFiles Win+E'
$WinE = 'HKCU:\Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}'
$Default = Join-Path $env:LOCALAPPDATA 'Programs\GFiles'
$Environment = 'HKCU:\Environment'
$Link = Join-Path ([Environment]::GetFolderPath('Programs')) 'GFiles.lnk'
$Desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) 'GFiles.lnk'
$Files = 'GFiles.exe', 'bin', 'rg.exe', 'fd.exe', 'glint-index.exe', 'LICENSE.txt', 'THIRD_PARTY_NOTICES.md', 'THIRD_PARTY_LICENSES.md', 'THIRD_PARTY_CRATES.md', 'uninstall.exe', 'GFiles.install.json'

$script:failed = 0
function Assert([string]$What, [bool]$Holds) {
    Write-Host "$($Holds ? '  ok    ' : '  FAILED') $What"
    if (-not $Holds) { $script:failed++ }
}
function Get-Value([string]$Key, [string]$Name) {
    $item = Get-Item -LiteralPath $Key -ErrorAction SilentlyContinue
    if ($item) { $item.GetValue($Name) }
}
function Get-Running { @(Get-Process -Name GFiles -ErrorAction SilentlyContinue) }
# What is in a folder that should be gone.
function Get-Left([string]$Folder) { (Get-ChildItem -LiteralPath $Folder -Recurse -Force -Name -ErrorAction SilentlyContinue) -join ', ' }
# Waits until it is so, for half a minute at most.
function Wait-Until([scriptblock]$So) {
    foreach ($i in 1..120) {
        if (& $So) { return $true }
        Start-Sleep -Milliseconds 250
    }
    $false
}
# Its exit code, or null if it still runs after two minutes. Not with -Wait, which waits for the helper too that the setup
# starts again. The code is only kept for who has a handle.
function Get-ExitCode([string]$Program, [string]$Arguments) {
    $done = Start-Process -FilePath $Program -ArgumentList $Arguments -PassThru
    $null = $done.Handle
    if ($done.WaitForExit(120000)) { $done.ExitCode }
}
function Install([string]$Arguments, [string]$Program = $Setup) {
    Write-Host "`n$(Split-Path $Program -Leaf) $Arguments"
    Assert 'the setup ends with 0' ((Get-ExitCode $Program $Arguments) -eq 0)
}
function Assert-Installed([string]$Folder) {
    $there = @(Get-ChildItem -LiteralPath $Folder -Force -ErrorAction SilentlyContinue | ForEach-Object Name | Sort-Object)
    Assert "$Folder has its files and no others: $($there -join ', ')" (-not (Compare-Object $there ($Files | Sort-Object)))
    $mark = Get-Content -LiteralPath (Join-Path $Folder 'GFiles.install.json') -Raw | ConvertFrom-Json
    Assert 'the list in the folder names them' (-not (Compare-Object ($mark.files | Sort-Object) ($Files | Where-Object { $_ -ne 'GFiles.install.json' } | Sort-Object)))
    $version = (Get-Item (Join-Path $Folder 'GFiles.exe')).VersionInfo.ProductVersion
    $said = & (Join-Path $Folder 'bin\gfiles.exe') --version
    Assert "gfiles in the terminal says its version: $said" ($LASTEXITCODE -eq 0 -and $said -eq "GFiles $version")
    Assert "Windows lists version $version" ($version -and (Get-Value $Uninstall 'DisplayVersion') -eq $version)
    Assert 'its uninstaller is this one' ((Get-Value $Uninstall 'UninstallString') -eq "`"$Folder\uninstall.exe`"")
    Assert 'the folder is remembered' ((Get-Value $App '') -eq $Folder)
}
function Uninstall([string]$Folder) {
    Write-Host "`nuninstall /S"
    # It copies itself away and goes on from there, so this one ends at once.
    Assert 'the uninstaller ends with 0' ((Get-ExitCode (Join-Path $Folder 'uninstall.exe') '/S') -eq 0)
    Assert 'the folder is gone' (Wait-Until { -not (Test-Path -LiteralPath $Folder) })
    Assert 'nothing runs any more' (Wait-Until { -not (Get-Running) })
    Assert 'Windows lists it no more' (Wait-Until { -not (Test-Path -LiteralPath $Uninstall) })
    Assert 'the shortcuts are gone' (-not (Test-Path -LiteralPath $Link) -and -not (Test-Path -LiteralPath $Desktop))
    Assert 'its key is gone' (-not (Test-Path -LiteralPath $App))
}

if ((Test-Path -LiteralPath $Uninstall) -or (Test-Path -LiteralPath $Default)) { throw 'GFiles is installed here already.' }

if ($Before) {
    # The processor that a program was made for, from its header.
    function Get-Machine([string]$Name) {
        $bytes = [IO.File]::ReadAllBytes((Join-Path $Default $Name))
        '{0:x4}' -f [BitConverter]::ToUInt16($bytes, [BitConverter]::ToInt32($bytes, 0x3c) + 4)
    }
    $Before = (Resolve-Path -LiteralPath $Before).Path
    $mark = Join-Path $env:LOCALAPPDATA 'dev.musiker15.gfiles\had-arm'
    # The test before this one had the setup for ARM here.
    Remove-Item -LiteralPath $mark -ErrorAction SilentlyContinue
    Install '/S' $Before
    Assert 'it is the one for x64' ((Get-Machine 'GFiles.exe') -eq '8664')
    Assert 'none for ARM has been here' (-not (Test-Path -LiteralPath $mark))
    # A search that still runs when the update comes. It waits for something to search in, and has a console of its own, as
    # the app's have: the setup ends it with Ctrl+C, which goes to all that share one.
    $search = [Diagnostics.ProcessStartInfo]::new((Join-Path $Default 'rg.exe'), 'x -')
    $search.UseShellExecute = $false
    $search.CreateNoWindow = $true
    $search.RedirectStandardInput = $true
    $search = [Diagnostics.Process]::Start($search)
    Install '/S /UPDATE'
    Assert-Installed $Default
    foreach ($name in 'GFiles.exe', 'glint-index.exe', 'rg.exe') { Assert "$name is made for ARM" ((Get-Machine $name) -eq 'aa64') }
    Assert 'the command for the terminal is too' ((Get-Machine 'bin\gfiles.exe') -eq 'aa64')
    Assert 'the search was ended' $search.WaitForExit(5000)
    Assert 'it says that it has been here' (Test-Path -LiteralPath $mark)
    Install '/S' $Before
    Assert 'the one for x64 is back' ((Get-Machine 'GFiles.exe') -eq '8664' -and (Get-Machine 'rg.exe') -eq '8664')
    Assert 'and can tell that there was one for ARM' (Test-Path -LiteralPath $mark)
    Assert 'the uninstaller ends with 0' ((Get-ExitCode (Join-Path $Default 'uninstall.exe') '/S') -eq 0)
    Assert 'Windows lists it no more' (Wait-Until { -not (Test-Path -LiteralPath $Uninstall) })
    # The setups up to 0.4.0 don't know the command for the terminal, so they leave it.
    Assert 'nothing is left but that command' (Wait-Until { -not (Get-ChildItem -LiteralPath $Default -Force -ErrorAction SilentlyContinue | Where-Object Name -ne 'bin') })
    if ($script:failed) { throw "$($script:failed) of these don't hold." }
    Write-Host "`nAll of it holds."
    return
}

Install '/S'
Assert-Installed $Default
$target = (Test-Path -LiteralPath $Link) ? (New-Object -ComObject WScript.Shell).CreateShortcut($Link).TargetPath : ''
Assert 'the Start menu opens it' ($target -eq (Join-Path $Default 'GFiles.exe'))
Assert 'nobody asked for one on the desktop' (-not (Test-Path -LiteralPath $Desktop))
Assert 'it starts by itself only where that was asked for' (-not (Get-Running))

# As the settings leave it: Win+E is the app's, and a helper waits for the key.
$exe = Join-Path $Default 'GFiles.exe'
$helper = "`"$exe`" --win-e-helper"
New-Item -Path "$WinE\shell\opennewwindow\command" -Force | Set-Item -Value "`"$exe`""
# A new account has no such key yet.
if (-not (Test-Path -LiteralPath $Run)) { New-Item -Path $Run | Out-Null }
Set-ItemProperty -LiteralPath $Run -Name $HelperValue -Value $helper
Start-Process -FilePath $exe -ArgumentList '--win-e-helper'
Start-Sleep -Seconds 6
# A list, whatever runs: a function hands over a list of one as the thing itself, which has no Count.
$first = @(Get-Running | ForEach-Object Id)
Assert 'the helper waits' ($first.Count -eq 1)

# And the command for the terminal is in the PATH, between two others.
$bin = Join-Path $Default 'bin'
$before = (Get-Item -LiteralPath $Environment).GetValue('Path', '', 'DoNotExpandEnvironmentNames')
Set-ItemProperty -LiteralPath $Environment -Name Path -Value "%USERPROFILE%\one;$bin;C:\two" -Type ExpandString

# An update as the app starts it when it quits, and one that someone asked for.
Remove-Item -LiteralPath $Link
foreach ($arguments in '/S /UPDATE', '/P /UPDATE /R /ARGS') {
    Install $arguments
    Assert-Installed $Default
    Assert 'a shortcut that was deleted stays away' (-not (Test-Path -LiteralPath $Link))
    Assert 'Windows still starts the helper' ((Get-Value $Run $HelperValue) -eq $helper)
    Assert 'the helper waits again, a new one' (Wait-Until { $now = Get-Running; $now -and -not ($now | Where-Object { $_.Id -in $first }) })
}
Assert 'the app was started after it' (Wait-Until { (Get-Running | Where-Object { $_.MainWindowHandle -ne 0 }) })
# It is still open: an update has to end it.
Install '/S /UPDATE'
Assert-Installed $Default
Assert 'the open one was ended' (Wait-Until { -not (Get-Running | Where-Object { $_.MainWindowHandle -ne 0 }) })

# Something that a setup which broke off left: the good one under another name, half of one under its own.
Get-Running | Stop-Process -Force
Assert 'nothing holds it' (Wait-Until { -not (Get-Running) })
Rename-Item -LiteralPath $exe -NewName 'GFiles.exe.old'
Set-Content -LiteralPath $exe -Value 'half'
Install '/S /UPDATE'
Assert-Installed $Default

Uninstall $Default
Assert 'Win+E is Windows'' again' (-not (Test-Path -LiteralPath $WinE))
Assert 'no helper is started any more' ($null -eq (Get-Value $Run $HelperValue))
$after = (Get-Item -LiteralPath $Environment).GetValue('Path', '', 'DoNotExpandEnvironmentNames')
Assert "the PATH is as it was: $after" ($after -eq '%USERPROFILE%\one;C:\two')
Set-ItemProperty -LiteralPath $Environment -Name Path -Value $before -Type ExpandString
Assert 'the settings stay' (Test-Path -LiteralPath (Join-Path $env:APPDATA 'dev.musiker15.gfiles'))

# Another folder, which the next setup finds by itself.
$other = Join-Path $env:LOCALAPPDATA 'Another place\GFiles'
Install "/S /NS /D=$other"
Assert-Installed $other
Assert 'without a shortcut' (-not (Test-Path -LiteralPath $Link))
# And back: the copy there goes, so that there is one.
Install "/S /D=$Default"
Assert-Installed $Default
Assert "the one before is gone: $(Get-Left $other)" (-not (Test-Path -LiteralPath $other))
Install "/S /NS /D=$other"
Assert-Installed $other
Assert "there is one again: $(Get-Left $Default)" (-not (Test-Path -LiteralPath $Default))
Set-Content -LiteralPath (Join-Path $other 'mine.txt') -Value 'mine'
Install '/S /UPDATE'
Assert 'it went to the same folder' ((Get-Value $App '') -eq $other -and -not (Test-Path -LiteralPath $Default))
Assert 'the uninstaller ends with 0' ((Get-ExitCode (Join-Path $other 'uninstall.exe') '/S') -eq 0)
Assert 'what someone put there stays, alone' (Wait-Until { (@(Get-ChildItem -LiteralPath $other -Force).Name -join ',') -eq 'mine.txt' })

if ($script:failed) {
    Write-Host "`n$($script:failed) of these don't hold." -ForegroundColor Red
    exit 1
}
Write-Host "`nAll of it holds."
