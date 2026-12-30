#requires -Version 7
<#
.SYNOPSIS
Installs GFiles for you, or takes it off again. No administrator rights needed.

.DESCRIPTION
Builds GFiles and puts it into a folder of its own with ripgrep, fd and the instant search service. A shortcut goes into
the Start menu. Nothing else on the PC changes: Win+E, opening folders and starting with Windows are
switches in GFiles' settings.

Run it from an ordinary terminal. What an app from the Microsoft Store starts may see a registry and an AppData of its own.

.PARAMETER Uninstall
Gives Win+E and folders back to what had them, then deletes the app and its shortcut. Settings and tabs stay.

.PARAMETER SkipBuild
Installs what `cargo build --release -p fg-app -p glint-index` built last.

.PARAMETER Target
The folder to install into, or to take off again.

.EXAMPLE
pwsh scripts/install.ps1
.EXAMPLE
pwsh scripts/install.ps1 -Uninstall
#>
[CmdletBinding()]
param(
    [switch]$Uninstall,
    [switch]$SkipBuild,
    [string]$Target = (Join-Path $env:LOCALAPPDATA 'Programs\GFiles')
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# The file that says a folder is GFiles' own. The app looks for it too (fg_shell::INSTALL_MARK).
$Mark = 'GFiles.install.json'
# The app's identity, on its shortcut and in the app (fg_shell::IDENTIFIER).
$Identifier = 'dev.musiker15.gfiles'
$Shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'GFiles.lnk'
$Repo = Split-Path $PSScriptRoot
$Target = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Target).TrimEnd('\')

# Every file an installed folder has, by its own list. Stops at a folder that isn't GFiles', or that has more in it.
function Assert-OwnFolder([string]$Folder) {
    # The setup program's copy has an entry in Windows' list of apps, which would lead nowhere.
    if (Test-Path -LiteralPath (Join-Path $Folder 'uninstall.exe')) {
        throw "The setup program installed the GFiles in $Folder. Take it off in Windows' settings first (Apps), or use -Target for another folder. Nothing was changed."
    }
    $list = Join-Path $Folder $Mark
    if (-not (Test-Path -LiteralPath $list)) {
        throw "$Folder isn't a GFiles folder: it has no $Mark. Nothing was changed."
    }
    $own = @((Get-Content -LiteralPath $list -Raw -Encoding UTF8 | ConvertFrom-Json).files) + $Mark
    $others = @(Get-ChildItem -LiteralPath $Folder -Force | Where-Object { $own -notcontains $_.Name })
    if ($others) {
        throw "$Folder also holds $($others.Name -join ', '), which GFiles didn't put there. Move that away first. Nothing was changed."
    }
}

# What runs from the folder: with -Helper what waits for Win+E while GFiles is closed (fg_shell::win_e), else GFiles.
function Get-Running([string]$Folder, [switch]$Helper) {
    $exe = Join-Path $Folder 'GFiles.exe'
    Get-CimInstance Win32_Process -Filter "Name = 'GFiles.exe'" |
        Where-Object { $_.ExecutablePath -eq $exe -and ($_.CommandLine -like '* --win-e-helper') -eq $Helper }
}

# Ends the helper, which has nothing to save, and says whether there was one.
function Stop-Helper([string]$Folder) {
    $helpers = @(Get-Running $Folder -Helper)
    foreach ($one in $helpers) {
        $process = Get-Process -Id $one.ProcessId -ErrorAction SilentlyContinue
        if ($process) {
            Stop-Process -InputObject $process -Force
            $process.WaitForExit(5000) | Out-Null
        }
    }
    $helpers.Count -gt 0
}

function Assert-NotRunning([string]$Folder) {
    $running = @(Get-Running $Folder)
    if ($running -and -not ($running | Where-Object { $_.CommandLine -notlike '* --file-dialog *' })) {
        throw 'GFiles still stands in for the Open or Save dialog of another program. Close that dialog, then run this again. Nothing was changed.'
    }
    if ($running) {
        throw 'GFiles is running. Quit it from its icon in the notification area, then run this again. Nothing was changed.'
    }
}

# A shortcut whose identity is the app's: the taskbar then keeps the two together, and Windows shows its notifications.
function New-AppShortcut([string]$Path, [string]$Exe) {
    if (-not ('GFilesInstall.Shortcut' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;

namespace GFilesInstall {
    [ComImport, Guid("00021401-0000-0000-C000-000000000046")]
    class ShellLink { }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("000214F9-0000-0000-C000-000000000046")]
    interface IShellLinkW {
        void GetPath([MarshalAs(UnmanagedType.LPWStr)] StringBuilder file, int length, IntPtr data, uint flags);
        void GetIDList(out IntPtr list);
        void SetIDList(IntPtr list);
        void GetDescription([MarshalAs(UnmanagedType.LPWStr)] StringBuilder name, int length);
        void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string name);
        void GetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] StringBuilder folder, int length);
        void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string folder);
        void GetArguments([MarshalAs(UnmanagedType.LPWStr)] StringBuilder arguments, int length);
        void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string arguments);
        void GetHotkey(out ushort key);
        void SetHotkey(ushort key);
        void GetShowCmd(out int show);
        void SetShowCmd(int show);
        void GetIconLocation([MarshalAs(UnmanagedType.LPWStr)] StringBuilder path, int length, out int icon);
        void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string path, int icon);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path, uint reserved);
        void Resolve(IntPtr window, uint flags);
        void SetPath([MarshalAs(UnmanagedType.LPWStr)] string file);
    }

    [StructLayout(LayoutKind.Sequential, Pack = 4)]
    struct PropertyKey { public Guid Format; public uint Id; }

    // VT_LPWSTR is all this needs. The size is that of a PROPVARIANT.
    [StructLayout(LayoutKind.Explicit, Size = 24)]
    struct PropVariant {
        [FieldOffset(0)] public ushort Type;
        [FieldOffset(8)] public IntPtr Text;
    }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")]
    interface IPropertyStore {
        void GetCount(out uint count);
        void GetAt(uint index, out PropertyKey key);
        void GetValue(ref PropertyKey key, out PropVariant value);
        void SetValue(ref PropertyKey key, ref PropVariant value);
        void Commit();
    }

    public static class Shortcut {
        public static void Create(string path, string exe, string folder, string identifier) {
            var link = (IShellLinkW)new ShellLink();
            link.SetPath(exe);
            link.SetWorkingDirectory(folder);
            link.SetIconLocation(exe, 0);
            // System.AppUserModel.ID
            var key = new PropertyKey { Format = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), Id = 5 };
            var value = new PropVariant { Type = 31, Text = Marshal.StringToCoTaskMemUni(identifier) };
            try {
                var store = (IPropertyStore)link;
                store.SetValue(ref key, ref value);
                store.Commit();
            } finally {
                Marshal.FreeCoTaskMem(value.Text);
            }
            ((IPersistFile)link).Save(path, true);
        }
    }
}
'@
    }
    [GFilesInstall.Shortcut]::Create($Path, $Exe, (Split-Path $Exe), $Identifier)
}

function Get-ShortcutTarget([string]$Path) {
    if (Test-Path -LiteralPath $Path) {
        (New-Object -ComObject WScript.Shell).CreateShortcut($Path).TargetPath
    }
}

function Uninstall-GFiles {
    if (-not (Test-Path -LiteralPath $Target)) {
        throw "There is no GFiles in $Target."
    }
    Assert-OwnFolder $Target
    Assert-NotRunning $Target
    $exe = Join-Path $Target 'GFiles.exe'
    # The app put its entries into the registry, and knows what was there before.
    $gone = Start-Process -FilePath $exe -ArgumentList '--remove-integration' -Wait -PassThru
    if ($gone.ExitCode -ne 0) {
        throw "GFiles couldn't give Win+E and folders back (exit code $($gone.ExitCode)). It is still installed, so that they don't open a missing program. Turn the switches off in its settings, then run this again."
    }
    # It ends by itself, after a few seconds.
    Stop-Helper $Target | Out-Null
    if ((Get-ShortcutTarget $Shortcut) -eq $exe) {
        Remove-Item -LiteralPath $Shortcut
    }
    Remove-Item -LiteralPath $Target -Recurse -Force
    Write-Host "GFiles is gone from $Target."
    if (Get-Service -Name GlintIndex -ErrorAction SilentlyContinue) {
        Write-Host 'The instant search service is still there, because Glint uses the same one. Its settings can turn it off.'
    }
    Write-Host "Settings and tabs are still in $env:APPDATA\$Identifier and $env:LOCALAPPDATA\$Identifier."
}

# The programs to install, each with the name it gets.
function Get-Program {
    Push-Location $Repo
    try {
        if (-not $SkipBuild) {
            # To the screen: what a function writes is otherwise part of what it gives back.
            cargo build --release -p fg-app -p fg-console -p glint-index --locked | Out-Host
            if ($LASTEXITCODE -ne 0) { throw "The build failed. Nothing was changed." }
        }
        $built = Join-Path (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).target_directory 'release'
        $app = Join-Path $built 'GFiles.exe'
        if (-not (Test-Path -LiteralPath $app)) {
            throw "There is no $app. Run this without -SkipBuild. Nothing was changed."
        }
        $programs = [ordered]@{ 'GFiles.exe' = $app }
        $tools = Join-Path $Repo 'crates\glint\binaries'
        $tool = { param($name) Get-ChildItem -Path $tools -Filter "$name*.exe" | Select-Object -First 1 }
        if (-not ((& $tool 'rg') -and (& $tool 'fd'))) {
            node scripts/fetch-tools.mjs | Out-Host
            if ($LASTEXITCODE -ne 0) { throw "ripgrep and fd couldn't be downloaded. Nothing was changed." }
        }
        foreach ($name in 'rg', 'fd') { $programs["$name.exe"] = (& $tool $name).FullName }
        # Without it GFiles can neither turn instant search on nor update it.
        $service = Join-Path $built 'glint-index.exe'
        if (-not (Test-Path -LiteralPath $service)) {
            throw "There is no $service. Run this without -SkipBuild. Nothing was changed."
        }
        $programs['glint-index.exe'] = $service
        $command = Join-Path $built 'gfiles-cli.exe'
        if (-not (Test-Path -LiteralPath $command)) {
            throw "There is no $command. Run this without -SkipBuild. Nothing was changed."
        }
        $programs['bin\gfiles.exe'] = $command
        $programs
    }
    finally { Pop-Location }
}

function Install-GFiles {
    # Before a build of several minutes.
    $there = (Test-Path -LiteralPath $Target) -and @(Get-ChildItem -LiteralPath $Target -Force).Count -gt 0
    if ($there) { Assert-OwnFolder $Target }
    Assert-NotRunning $Target
    $programs = Get-Program

    # Whole beside the old one first, so there is never half a version in its place.
    $new, $old = "$Target.new", "$Target.old"
    foreach ($left in $new, $old) {
        if (Test-Path -LiteralPath $left) {
            # An empty one is all that is left when a run stops before the list is in it.
            if (Get-ChildItem -LiteralPath $left -Force) { Assert-OwnFolder $left }
            Remove-Item -LiteralPath $left -Recurse -Force
        }
    }
    New-Item -ItemType Directory -Path $new -Force | Out-Null
    $about = [ordered]@{
        version   = (Select-String -Path (Join-Path $Repo 'crates\fg-app\Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
        commit    = "$(git -C $Repo rev-parse HEAD)"
        changed   = [bool](git -C $Repo status --porcelain --untracked-files=no)
        installed = (Get-Date).ToString('yyyy-MM-ddTHH:mm:sszzz')
        files     = @($programs.Keys | ForEach-Object { ($_ -split '\\')[0] })
    }
    # The list first: a copy that breaks off can be told for GFiles' own next time.
    [IO.File]::WriteAllText((Join-Path $new $Mark), ($about | ConvertTo-Json))
    New-Item -ItemType Directory -Path (Join-Path $new 'bin') | Out-Null
    foreach ($name in $programs.Keys) {
        Copy-Item -LiteralPath $programs[$name] -Destination (Join-Path $new $name)
    }

    # It may have been started during the build.
    Assert-NotRunning $Target
    $helped = Stop-Helper $Target
    try {
        if (Test-Path -LiteralPath $Target) { Rename-Item -LiteralPath $Target -NewName (Split-Path $old -Leaf) }
        try { Rename-Item -LiteralPath $new -NewName (Split-Path $Target -Leaf) }
        catch {
            if (Test-Path -LiteralPath $old) { Rename-Item -LiteralPath $old -NewName (Split-Path $Target -Leaf) }
            throw
        }
    }
    finally {
        # The new one, or the old one again.
        if ($helped) { Start-Process -FilePath (Join-Path $Target 'GFiles.exe') -ArgumentList '--win-e-helper' }
    }
    if (Test-Path -LiteralPath $old) { Remove-Item -LiteralPath $old -Recurse -Force }
    # One entry in the Start menu: a second copy leaves it to the one that is there.
    $opens = Get-ShortcutTarget $Shortcut
    $exe = Join-Path $Target 'GFiles.exe'
    if ($opens -and $opens -ne $exe -and (Test-Path -LiteralPath $opens)) {
        Write-Host "The Start menu still opens $opens."
    }
    else { New-AppShortcut $Shortcut $exe }
    Write-Host "GFiles $($about.version) ($($about.commit.Substring(0, 8))) is in $Target."
    Write-Host 'Win+E, opening folders and starting with Windows are off until you turn them on in its settings.'
}

try {
    if ($Uninstall) { Uninstall-GFiles } else { Install-GFiles }
}
catch {
    # The sentence alone, without PowerShell's quote of the script around it.
    Write-Host $_.Exception.Message -ForegroundColor Red
    exit 1
}
