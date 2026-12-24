# Stage 3i: other programs' dialogs, quick search, and the rest of Glint

| Where | What is new |
|---|---|
| Open and Save dialogs | GFiles in place of Windows' own, for every program, once **Settings → Advanced → Open and Save dialogs** is on |
| `Ctrl+Alt+G` | Takes a program's own Open or Save dialog to the folder GFiles shows |
| Quick search | A small window over any program that finds files on every drive. Its keys are off until you choose some under **Settings → General**; the icon in the notification area opens it too |
| Search results | A bar over them says what was found where, with Save, Stop and the way to search inside the files |
| Sidebar | The searches you saved, once there is one |
| Over a folder | Its name, what is in it and a button for each kind; its README. Both are off until you switch them on under **Settings → Files and folders** |
| Gallery | The years and months at the side |
| XYplorer | What is tagged there from now on comes along, once its tags were brought in |

Glint's crates changed in [patches 95 and 96](glint-patches.md).

## 1. The dialogs

Nothing is loaded into the other program. Its own dialog stays, invisible, and a GFiles in a process of its own stands over
it. What you choose there is typed into the dialog and its button is pressed. The dialog comes back

- when that process ends without an answer, fails, or shows no window within four seconds,
- when GFiles starts and finds one that a process left behind,
- when you choose Windows' dialog in the menu of the strip, once or for this program always.

Closing the window, `Esc` and `Ctrl+W` cancel the dialog. A copy started in the window keeps it until the copy is done.

Programs that run as administrator keep Windows' dialogs, because Windows lets nobody else at them. With Glint running
beside it, whichever hears of a dialog first takes it. A Glint without patch 96 that *starts* while a GFiles stands over a
dialog shows Windows' dialog again beside it.

## 2. Quick search

Another program may have the keys already. The settings say so, and the ones you chose before stay off. Keys with Shift alone
aren't taken for a letter, because nobody could type it any more.

## 3. Checked

Each rule has a test. The dialogs have some with real dialogs of Windows, made by the test itself.

REVIEW
Not checked yet: any of this on the screen, and the dialogs of real programs.

## 4. Where it differs on purpose

- Files has none of this, so what takes room or keys is off at first.
- The window for a dialog has one tab, no toolbar for the disk map, no Shelf and no status bar.
