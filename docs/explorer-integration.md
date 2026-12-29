# Opening folders from File Explorer

GFiles can open folders for the rest of Windows. These options are off until you turn them on in **Settings → Advanced**, and none needs administrator rights.

> [!NOTE]
> Coming from Files? Turn off *Set Files as the default file manager* there first, then turn the switches on here. Files deletes the whole Win+E key when it is turned off, whoever wrote it last.

-   **Open in GFiles from File Explorer** adds *Open in GFiles* to the right-click menu of folders, drives, network shares and the empty space in a folder or on the desktop. On Windows 11 it's under **Show more options** (or Shift+right-click): Windows 11's shorter menu only lists apps that ship as packages.
-   **Open folders in GFiles by default** makes that entry what a double-click runs. Double-clicking a folder in File Explorer or on the desktop opens it in GFiles, and so does anything else that opens a folder the default way, such as `start C:\Projects` in a terminal. Apps that ask Windows to *explore* a folder instead (Chromium and Electron apps do, for their *Open folder*) get GFiles too: the option takes the folders' `explore` verb, which is on no menu. Turning it on turns the menu entry on too (the bold entry at the top of a folder's menu is the default), and turning the menu entry off turns it off.
-   **Win+E opens GFiles** makes Win+E open GFiles' home page instead of File Explorer, through the key Windows reads for that shortcut. Newer builds of Windows 11 may not read it, and there it works while GFiles is running ([below](#wine-on-newer-builds-of-windows-11)). It turns the menu entry on too, and turning the menu entry off turns it off.

**What stays with File Explorer.** Only plain file-system folders change. Drives keep opening in File Explorer when double-clicked (their menu has *Open in GFiles*), and so do This PC (Win+E aside, when it opens GFiles), Home, the Recycle Bin, Control Panel, libraries, Network, phones and special folders such as Fonts. File Explorer's own *Open* stays on every folder's menu, `explorer.exe C:\Projects` still opens File Explorer, and the Open and Save dialogs of other apps still go into folders.

**Show in folder.** Apps that show a file in its folder (a browser's *Show in folder*, Obsidian's *Show in system explorer*, VS Code's *Reveal in File Explorer*, *Open file location*) mostly ask Windows for a window of the folder with the file selected (`SHOpenFolderAndSelectItems`). With folders opening in GFiles by default, Windows opens the folder in GFiles, then looks among File Explorer's windows for one showing it, to tell it the file. So for 5 seconds after GFiles is handed a folder, a stand-in for it waits there, a hidden window Windows can tell the file to (`crates/glint-explorer/src/platform/shell_window.rs`), and the file is selected in the folder's tab as soon as Windows names it. Windows knows a folder in your profile by two names, one under Documents, Downloads or the profile itself and one down from the drive, and looks for the one the app gave it, so the stand-in waits under both. A launch that hands its folder to the running GFiles stays that long, or until a moment after it has passed the file on, without a window.

**Anything GFiles can't open goes to File Explorer.** Before a window shows, GFiles checks what it was given. This PC and the Recycle Bin (by their `::{CLSID}` or `shell:` names), the usual known folders (`shell:Downloads`, `shell:Desktop`, `shell:My Pictures`…) and `file:///` URLs open in GFiles, This PC as the home page. Other `shell:` and `::{CLSID}` locations, other URLs, a missing path, a share on another computer that keeps you out and a drive with no disc are handed to File Explorer's own *Open*, which shows them as it always did (for the share it can ask for another user name and password). That *Open* never comes back to GFiles, even when folders open in GFiles by default. A folder on this PC that you may not list does open in GFiles, and its tab says so.

**One switch for all of it.** **Use GFiles as the main file explorer** turns on the three above together with *Keep running in the tray* and *Start with Windows*, so that GFiles is there for them from sign-in on. Turned off, folders and Win+E are File Explorer's again. GFiles stays in the tray and on File Explorer's menu. The Open and Save dialogs of other programs aren't part of it, because GFiles can't stand in for them yet.

## Win+E on newer builds of Windows 11

Since an update of late 2026, Windows 11 24H2 and later (builds 26100 and up) may start File Explorer for Win+E without reading the registry key, whichever file manager wrote it ([report](https://github.com/shadijhade/glint/issues/62)). Microsoft turns this on PC by PC. On those builds a running GFiles therefore takes Win+E itself, while the switch is on, with a low-level keyboard hook (`crates/glint-win/src/hotkey/taken.rs`). The hook looks only for E with a Windows key down, and passes every other key on.

Two cases stay with Windows, which then reads the key or opens File Explorer: GFiles isn't running, and the window in front runs as administrator (Windows keeps its keys from programs with fewer rights). *Keep running in the tray* and *Start with Windows*, in **Settings → Advanced**, keep GFiles there. On these builds the Win+E switch comes with a button that turns both on. Closing the window leaves GFiles running in the notification area unless you turn that off.

For the first case there is a helper: **Win+E opens GFiles even when it isn't running** under **Settings → Advanced**. It is GFiles.exe started as `GFiles.exe --win-e-helper` with Windows (a value `GFiles Win+E` in the Run key). It has no window, waits for the key and starts GFiles. Switched off, uninstalled or with Win+E given back to File Explorer, it ends within a few seconds.

## The copy from the Microsoft Store

Windows keeps what a packaged app writes to the registry to itself, so File Explorer never sees entries of the Store's
copy. *Open in GFiles* and opening folders by default are greyed out there; the setup's copy has them. Win+E works through
the helper alone: **Settings → Advanced → Win+E opens GFiles** starts it, and a startup task of the package starts it at each
sign-in. It takes the key with the same hook, on every Windows. If Windows' **Startup apps** has turned the task off, turn it
on there again.

What it newly makes directly in `%APPDATA%` or `%LOCALAPPDATA%` Windows keeps to it as well, and removes with it. In the folders
that are in there already, files go where you put them. [More about the package](../crates/fg-app/msix/README.md#appdata)

## The command line

`GFiles.exe [folder or file]…` opens each folder in a new tab; a file opens its folder with the file selected, and a zip or 7z archive opens like a folder. Relative paths are relative to the current folder. `this-pc:` opens the home page, and File Explorer's own switches are understood: `/select,<path>` opens the folder the item is in with the item selected, and `/e`, `/n` and `/root` are passed over. `--tray` starts GFiles without showing its window, if none is running yet, and `--remove-integration` is for the [uninstaller](#never-a-missing-program). `--quick-search` opens quick search, in the GFiles that runs or in a new one.

GFiles runs once per user. Starting it again, from the Start menu or with folders, brings the open window to the front (restored if it was minimized) and opens those folders as new tabs after the others. A second launch hands over its folders and quits in about 80 ms, a figure measured with `Glint.exe`, which starts the same way. At start, a folder that's already one of the restored tabs switches to that tab instead of opening another.

## What it changes

Everything is per user, under `HKEY_CURRENT_USER\Software\Classes`, where `<exe>` is the installed `GFiles.exe`:

| Key | Values |
| :--- | :--- |
| `Directory\shell\GFiles` | `(Default)` = `Open in GFiles`, in the language GFiles is set to, `Icon` = `<exe>,0` |
| `Directory\shell\GFiles\command` | `(Default)` = `"<exe>" "%V"` |
| `Directory\Background\shell\GFiles` and its `command` | the same |
| `Drive\shell\GFiles` and its `command` | the same |
| `Directory\shell\explore` and its `command`, while folders open in GFiles by default | `ProgrammaticAccessOnly` = empty, and the `command`'s `(Default)` = `"<exe>" "%V"` |
| `CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command` (Win+E) | `(Default)` = `"<exe>" "this-pc:"`, `DelegateExecute` = empty |

`%V` is the folder, the folder whose empty space was clicked, or the drive. Opening folders by default sets `Directory\shell` `(Default)` = `GFiles`, and keeps what was there before in `Directory\shell\GFiles`, `PreviousDefault` (with its type), or nothing if there was no value. Win+E's key keeps what it ran before in `PreviousWinECommand` and `PreviousWinEDelegate`. Windows' own default for folders lives in `HKEY_LOCAL_MACHINE` and isn't touched, and neither is its `explore` (`Folder\shell\explore`, which folders fall back to once GFiles' is gone). An `explore` another app put there is left as it is. Where folders open in GFiles by default and `explore` is missing, GFiles adds it when it next starts.

Turning the options off puts the previous default back (unless something else has changed it since), deletes `explore` where it runs a `GFiles.exe`, deletes the three `GFiles` keys, deletes `Directory\shell`, `Directory\Background\shell`, `Drive\shell` and the keys above them only if nothing else is in them, and tells File Explorer the associations changed. Turning Win+E off puts back what its key ran before and deletes the key if nothing is left in it, but only when it runs a `GFiles.exe`; another app's is left as it is. The registry is then as it was before.

## Never a missing program

The entries run the exe where it is, so a copy that moved or was deleted would leave File Explorer unable to open folders. To prevent that:

-   **Only an installed copy can turn them on**: one that the setup program, Scoop or `scripts/install.ps1` put there. The setup and the script leave `GFiles.install.json` in the folder. A copy from Scoop can't start with Windows, and has no helper for Win+E. In any other copy, a dev build or a [portable one](portable.md), the switches are greyed out.
-   **The uninstaller removes them.** Each of the three runs `GFiles.exe --remove-integration`, which takes the entries out if they run the copy being uninstalled, puts back what Win+E and folders opened with before, takes out *Start with Windows* and ends with 0. When it ends with 1, something was left. The script and Scoop then don't delete GFiles, so it stays where the entries run it, and the setup's uninstaller asks whether to go on.
-   **Every start checks them.** If they run an exe that's gone, the installed copy points them at itself, and any other copy removes them. Win+E counts when its command runs a `GFiles.exe`.

## Where it is in the code

-   `crates/glint-explorer/src/platform/launch.rs`: sorting the command line out, handing what GFiles can't open to File Explorer, and later launches (a named mutex decides which copy is first; a later copy sends its folders to the first one's hidden message window as `WM_COPYDATA`, which lets the window come to the front without pressing keys for it).
-   `crates/fg-shell/src/launches.rs`: what GFiles does with a later launch.
-   `crates/glint-core/src/verbs.rs`: the registry entries, their tests (on a scratch key, compared before and after), and the check at start. It can also tell a copy installed with Scoop.
-   `crates/glint-core/src/win_e.rs`: when a running GFiles takes Win+E itself, following the registry entry.
-   `crates/fg-shell/src/integration.rs`: `--remove-integration`, which every uninstaller calls.
-   `crates/glint-explorer/src/explorer/requested.rs`: `open_requested` puts the folders in tabs. `crates/glint-views/src/components/settings/integration.rs`: the three switches.

## Trying it without touching your GFiles

A release build runs once per session, under one name that every release build shares, so it hands its folders to your installed GFiles if that's running, and the entries it adds have the installed one's name. A debug build (`cargo run -p fg-app`) has an instance name of its own and starts next to an installed GFiles, but it is not an installed copy, so the switches are greyed out in it and it cannot write the entries. Try changes to the entries and the uninstaller like this:

1.  Use a machine or a Windows account you can lose: every installed copy uses the same registry keys and the same Start menu entry, also one that `-Target` put into another folder, so a test copy would get in the way of your own.
2.  Install it with `pwsh scripts/install.ps1`, which builds it first.
3.  Turning the options on changes File Explorer for your account while they're on. Before you do, export `HKCU\Software\Classes\Directory` and `HKCU\Software\Classes\Drive` with `reg export`, and compare afterwards.
4.  Quit GFiles from its icon in the notification area and uninstall it with `pwsh scripts/install.ps1 -Uninstall`.

Run these from an ordinary terminal. A packaged app that virtualizes the registry (some Microsoft Store apps do) keeps what the programs it starts write to `HKEY_CURRENT_USER` to itself, so File Explorer would never see the entries.
