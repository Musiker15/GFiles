# Portable GFiles

`GFiles-portable.zip` is a GFiles that keeps everything it saves in its own folder. It suits a USB stick, or a PC where
you don't want to install anything.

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
- turning the service for instant search on or off. It uses the service if an installed GFiles or Glint turned it on.

It runs beside an installed GFiles, and neither reads the settings of the other. If you open the same portable folder
twice, for example over the network from two PCs, only the first one saves.

## A newer version

It says when there is one, but doesn't update itself. Quit GFiles, then unpack the new zip over the folder. `data` isn't in
the zip, so your settings stay.

## How it is made

`scripts/portable.mjs` unpacks a release's setup program, leaves out the uninstaller and adds `.portable`. The programs
are the same files, byte for byte. The code is `crates/glint-core/src/portable.rs`.
