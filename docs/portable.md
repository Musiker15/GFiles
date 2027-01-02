# Portable GFiles

`GFiles-portable.zip` is a GFiles that keeps everything it saves in its own folder. It suits a USB stick, or a PC where
you don't want to install anything. `GFiles-portable-arm64.zip` is the one for PCs with an ARM processor. A stick for both kinds of
PC takes the first, which Windows 11 translates on ARM.

Unpack it into a folder where you may write, and start `GFiles.exe`. Settings, tabs, tags and history go into the folder
`data` beside it. To back it up or take it along, copy the folder.

## What makes it portable

The file `.portable` beside `GFiles.exe`. What is in it doesn't matter. Put one next to any copy that wasn't installed and
that copy is portable from its next start. A copy that the setup program, Scoop or `scripts/install.ps1` installed ignores
it, because Windows has entries that start that one.

## What it leaves alone

A portable copy changes nothing on the PC. That is why these are switched off in it:

- `Win+E`, opening folders, and the entry in File Explorer's menu
- starting with Windows
- the command `gfiles` in every terminal. It is in the folder `bin` and [runs by its path](command-line.md)
- turning the service for instant search on or off. It uses the service if an installed GFiles or Glint turned it on, and can [read the drives itself](#instant-search-without-the-service)
  otherwise.

It runs beside an installed GFiles, and neither reads the settings of the other. If you open the same portable folder
twice, for example over the network from two PCs, only the first one saves.

## Instant search without the service

An installed GFiles has a service that reads the drives, which takes an administrator once. A portable copy can read them
itself: **Settings → Search → Read the drives while GFiles runs**. It is off until you switch it on. If the service of an
installed copy runs on the PC, that one is used, as it knows more.

A second process, `glint-index.exe` from the same folder, goes through your fixed NTFS drives once, in the background and
with low priority. After that it follows the change journal that Windows keeps, and it ends with GFiles. Until it has read a
drive, GFiles searches there as before. A drive with 2.7 million files and folders took three quarters of a minute here, and a
million of them need about 110 MB of memory.

With it you get search as you type, folder sizes and the disk usage map. These still need the service:

- **Moved and deleted**, and **Growth** in the map
- the files with a tag across a whole drive
- what is in folders that your account can't open

What it read is in memory only and gone with GFiles, so no file names of other people's PCs end up on your stick. If you use
the copy on your own PC only, switch on **Keep it for the next start**: the names go into `data\index` then, and the next start
only reads what changed. Each account of a PC has its own index there. Switching it off deletes them all, at the latest
when GFiles starts the next time.

If [Everything](instant-search.md#with-everything) runs on the PC, GFiles can ask that instead: **Settings → Search → Search with
Everything**. That needs no administrator and leaves nothing behind.

GFiles doesn't read ReFS drives, nor a drive without a change journal, as only an administrator can turn that on. It leaves out
folders whose files are made up by another program (as with Git's virtual file system) and folders of a cloud that were never
opened, since listing them would fetch them. If a folder is
closed to your account while GFiles runs, search still finds what was in it until the next start.

## A newer version

It says when there is one, but doesn't update itself. Quit GFiles, then unpack the new zip over the folder. `data` isn't in
the zip, so your settings stay.

## How it is made

`scripts/portable.mjs` unpacks a release's setup program, leaves out the uninstaller and adds `.portable`. The programs
are the same files, byte for byte. The code is `crates/glint-core/src/portable.rs`.
