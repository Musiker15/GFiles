# Stage 2b: security and the other pages of the properties window

Stage 2b added the four pages the [properties window](stage-2a-check.md) still lacked beside Files v4.4, and two things
on its first page. The code is in `fg-properties` (reading and writing), `fg-views` (the pages) and `fg-shell`. The only
change to Glint's crates is [patch 30](glint-patches.md).

| Page | What it shows | What can be changed |
|---|---|---|
| Security | Who may do what with a file, a folder or a drive | Entries that aren't inherited: add, remove, allow, deny |
| Security, "Advanced permissions" | Every entry with its type, access and reach, and the owner | Type, access and reach of an entry that isn't inherited; the owner |
| Signatures | Who signed a file, each signature checked by itself | |
| Compatibility | The compatibility settings of a program, or of the program a shortcut starts | All of them, for your account |
| Library | The folders of a Windows library | Add and remove folders, choose the one new files are saved in |
| General | How big an archive is unpacked | The album cover of one or more songs |

Everything is written on "Save", permissions last of all. The exception is a new owner, which is set as soon as an
account is chosen, because without it some permissions can't even be seen.

The button to Windows' own dialog is still there.

## 1. Speed

The properties of a shortcut to a program, which bring the security, signatures and compatibility pages along, are on
the screen 25 ms after the key: ten times, 25.0 ms in the middle and 29.7 ms at most. The limit was 150 ms.

The comparison with Glint was made on 22 December 2026 with `scripts/compare.ps1`: 10 starts per app, 5 window runs of
GFiles and 3 of Glint in a folder of 100,000 empty files. Times in ms.

| Measure | Glint median | Glint p95 | GFiles median | GFiles p95 | GFiles off by |
|---|---|---|---|---|---|
| Start, first measured run | 421.3 | | 350.4 | | −16.8 % |
| Start, warm (9 runs) | 321.8 | 364.1 | 319.3 | 352.9 | −0.8 % |
| Start, warm, GFiles with its info pane | 321.8 | 364.1 | 320.8 | 365.5 | −0.3 % |
| Start, warm, five tabs | 334.3 | 355.0 | 307.3 | 326.4 | −8.1 % |
| open: draw | 2.84 | 3.76 | 3.94 | 4.77 | +38.5 % |
| scroll: draw | 2.78 | 3.72 | 2.41 | 3.11 | −13.1 % |
| scroll: input to frame | 4.49 | 4.49 | 4.53 | 4.53 | +0.8 % |
| scroll: present | 2.10 | 2.31 | 2.47 | 2.68 | +17.6 % |
| change view: draw | 3.37 | 5.08 | 3.23 | 4.69 | −4.0 % |
| grid scroll: draw | 4.45 | 5.26 | 3.30 | 4.65 | −25.8 % |
| grid scroll: present | 0.40 | 1.56 | 1.57 | 2.00 | +294.2 % |
| grid zoom: draw | 3.25 | 4.86 | 2.89 | 5.23 | −11.2 % |

- No start is slower than Glint's.
- `open: draw` misses the goal of 10 % in this table. In about half of the runs GFiles draws only 6 to 20 frames while it
  opens the folder, and those first frames are the expensive ones. Glint always draws 320 or more. Six more runs of
  GFiles gave 2.4 to 2.6 ms with 45 to 80 frames, and 4.2 to 4.8 ms with 7 or 8. Why the number varies is still open.
- `present` is still slower than Glint's, by 0.4 ms a frame when scrolling a list and 1.2 ms over tiles. The cause is
  open since stage 1d.

## 2. Checked

The tests work on made-up files in temporary folders. They write real permissions, tags and library files there and read
them back. No test shows a prompt for an administrator, and none touches a real library or the real compatibility
settings.

For the rules that protect data, the fault was built in on purpose once to see the test fail: a list of permissions that
another program changed meanwhile isn't written over, entries GFiles can't show stay byte for byte, unknown
compatibility words stay, and so do all other tags of a song. If writing a cover fails, the song is what it was and no
copy is left. The only exception is when Windows has already taken the song away and can't give the copy its name: then
the copy stays, with the song and its new cover in it.

A review of the whole stage found faults that these tests had missed. Songs could lose tags whose sizes or comments were
written in an unusual way, an entry turned from "Deny" to "Allow" still kept the file shut, and Delete could take
another entry than the one with the keyboard. All of them are fixed, each with a test that failed before.

Not looked at yet, because it takes the screen or a prompt for an administrator:

- The new pages on the screen beside Files and Windows' dialog, in dark and light, at 100 % and 150 %, with the keyboard
  only and with a screen reader. Tests cover the names, roles and keys.
- Changing the owner of a real file through Windows' prompt. The process behind it is tested without the prompt.
- A song with a new cover in a player.

## 3. Where it differs from Files on purpose

- Permissions can be edited. In Files v4.4 the boxes are always gray, and only "Read and execute" can be added.
- Adding or removing an entry leaves the inheritance alone. Files switches it off along the way.
- GFiles asks before it saves an entry that denies something, permissions of a whole drive, or anything in Windows' own
  folder. It also asks when the entries were in an unusual order, because saving puts them into the usual one.
- If the permissions have changed since the window read them, GFiles says so and reads them again.
- Each signature is checked by itself. Files checks once and shows that result for all of them. Files signed through a
  Windows catalog, such as `notepad.exe`, are recognized; Files says they have no signature.
- Compatibility settings are saved without a prompt for an administrator, and words GFiles doesn't know stay. Files
  deletes them.
- A library's locations are counted as folders under "Contents", so the number is higher than in Files.
- A cover is written into a copy, which takes the song's place once GFiles has read it back. The other tags stay, also
  those GFiles doesn't know. If one would get lost, the song isn't changed. Other pictures of the song stay too when the
  cover is changed; "Remove album cover" takes all of them out.
- A picture for a cover may have up to 10 MB. BMP becomes PNG.
- "Uncompressed size" has no line when an archive is encrypted, broken, on a network drive, or doesn't say how big its
  contents are.

## 4. Known gaps

- Inheritance can be switched off and on since [stage 6m](stage-6m-check.md). The permissions of subfolders can't be reset. Files
  doesn't offer it either; Windows' dialog does.
- An item without any list of permissions gets no entries here, because the first one would shut everyone else out.
- Only the owner can be changed as an administrator. To change the permissions of someone else's file, become its owner
  first. A new owner is set for the item alone, not for what is in it.
- Compatibility settings "for all users" can be changed since [stage 6m](stage-6m-check.md).
- A program renamed in the window keeps its settings since [stage 3j](stage-3j-check.md). One renamed in a list doesn't, as in
  Windows.
- WMA, MKV, WebM and MOV files get no new cover, and neither does a song whose tags are damaged.
- A song that has several names on the drive (hard links) gets its new cover under one of them. The others keep the song
  as it was.
- "Remove album cover" writes every chosen song anew, also those without a cover.
- On a mapped network drive, changing the owner says that the item isn't there any more, because the administrator
  doesn't have that drive.
- If the window is closed while the owner is being changed and that fails, nothing says so.
- The library page is reached through the section "Libraries" of the sidebar, which came with
  [stage 2c](stage-2c-check.md) and is off until you switch it on, or through `%APPDATA%\Microsoft\Windows\Libraries`.
