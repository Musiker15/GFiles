# Stage 3i: other programs' dialogs, quick search, and the rest of Glint

| Where | What is new |
|---|---|
| Open and Save dialogs | GFiles in place of Windows' own, for every program, once **Settings → Advanced → Open and Save dialogs** is on |
| `Ctrl+Alt+G` | Takes a program's own Open or Save dialog to the folder GFiles shows |
| Quick search | A small window over any program that finds files on every drive. Its keys are off until you choose some under **Settings → Search**; the icon in the notification area opens it too |
| Search results | A bar over them says what was found where, with Save, Stop and the way to search inside the files |
| Sidebar | The searches you saved, once there is one |
| Over a folder | Its name, what is in it and a button for each kind; its README. Both are off until you switch them on under **Settings → Files and folders** |
| Gallery | The years and months at the side |
| XYplorer | What is tagged there from now on comes along, once its tags were brought in |

Glint's crates changed in [patches 95 to 97](glint-patches.md).

## 1. The dialogs

Nothing is loaded into the other program. Its own dialog stays, invisible, and a GFiles in a process of its own stands over
it. What you choose there is typed into the dialog and its button is pressed. The dialog comes back

- when that process ends without an answer, fails, or shows no window within four seconds,
- when GFiles starts and finds one that a process left behind,
- when you choose Windows' dialog in the menu of the strip, once or for this program always.

Closing the window, `Esc` and `Ctrl+W` cancel the dialog. If it asks something first or its program is busy, it is seen again.

The window outlives the GFiles that started it. If it then crashes, nobody shows the dialog again until GFiles starts the next
time. A copy started in the window keeps it until the copy is done.

Programs that run as administrator keep Windows' dialogs, because Windows lets nobody else at them. With Glint running
beside it, whichever hears of a dialog first takes it. A Glint without patch 96 that *starts* while a GFiles stands over a
dialog shows Windows' dialog again beside it.

## 2. Quick search

Another program may have the keys already, and the settings say so then. Every other program loses the keys you choose. So
`Ctrl+C` and the like aren't taken, nor is what types a sign: Shift with a letter, or Ctrl and Alt with a key that has one on
Alt Gr, such as the `@` on a German keyboard.

## 3. Checked

Each rule has a test. The dialogs have some with real dialogs of Windows, made by the test itself.

A review of the whole stage by someone who hadn't written it found fifteen things. The ones that mattered, all fixed:

- The window for a dialog was shown at once and empty, before its folder was there.
- Quick search took `Ctrl+C` for its keys, and no program could have copied any more.
- "Open all" on a tag gave the program one file of several.
- Full screen and the small window worked over a dialog, and every later dialog had that size.
- A dialog that didn't close when it was cancelled stayed invisible.
- `Ctrl+T` lost the folder you had gone to.

On the screen we searched a folder with those below it and saved the search, looked at the gallery with its months, at the
head over a folder and at a README, and used quick search from its keys. The dialogs of a small program of our own came up
in GFiles: the one to open gave the file, the one to save asked before it replaced one, and it could be cancelled.
`Ctrl+Alt+G` brought Windows' own dialog to the folder that was open. That found one fault, now fixed: the bar over the
results had English quotation marks.

Not checked yet: the dialogs of large programs that people use, such as Office or a browser.

## 4. Where it differs on purpose

- Files has none of this, so what takes room or keys is off at first.
- The window for a dialog has one tab, no toolbar for the disk map, no Shelf and no status bar.
