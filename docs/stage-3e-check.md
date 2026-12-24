# Stage 3e: keys, toolbar and commands

Every command now has a name, and the keys, the toolbar, the settings and the import all go by it. The table is in
`crates/fg-shell/src/commands.rs`. Where Files has the command, it is called what Files calls it. Glint's crates changed
in [patches 75 to 78](glint-patches.md).

| Where | What is new |
|---|---|
| Settings → Actions | Keys to change, for one command or all back to the first ones |
| Toolbar | Buttons of your choice, on seven kinds of files, in the Recycle Bin and otherwise |
| Commands | Light and dark theme, extensions, files that start with a dot, sorting and grouping by each column, clearing the selection, help (F1) |
| Filter bar | A box over the list that filters it by name (`Ctrl+Shift+F`) |
| Hop mode | Letters on the buttons of the bars, in the status bar and on the home page |
| Import from Files | Keyboard shortcuts, the buttons of the toolbar, the filter bar |

## 1. Rules for keys

- A key does one thing. Giving it to another command takes it from the first one, after a question.
- Letters alone can't be chosen, since they jump to a file. Neither can the arrows, Tab, Escape or what Windows keeps for
  itself, such as Alt+F4. Enter and Backspace stay with the commands they have.
- A key that edits text, such as Ctrl+V, works for a command only while the list has the keyboard. In a box it still
  edits.
- Ctrl+1 to Ctrl+9 and Alt+1 to Alt+9 belong together and stay as they are.
- Only what differs from the first keys is saved. A name or a key in the file that makes no sense is passed over, so a
  broken file locks nobody out.

## 2. Speed

The toolbar asks for all of its buttons at once what they can do, so what is selected is looked at once for each change.

What it found out is kept until the tab, the selection or a setting changes. Before that, with 100,000 files selected and a
debug build, a frame took 135 ms with the toolbar and 21 without. Now it is 24 and 20.

## 3. Checked

A test goes through the list of [Files' actions](feature-parity.md) and fails if one is neither in the table nor left
out with a reason. Another one gives every key there is to a few commands in turn and sees that no key ends up with two.
For the rules above the rule was broken on purpose to see its test fail.

A review of the whole stage found 13 faults the tests had missed. All are fixed:

- Backspace given to "Delete" would have deleted a file while someone typed a new name for it. Enter and Backspace now
  stay with their own commands.
- Windows reports Ctrl+Shift+1 as Ctrl and an exclamation mark, so one key could have ended up with two commands.
- The settings listed 25 commands twice, and a command whose last key was taken away couldn't get one again.
- A second window kept the old keys, and a toolbar changed there was lost.
- "Select all", "Open" and two more buttons did nothing while the keyboard was in a box, and "Flat view" couldn't be
  switched off by its button.
- The import could take away a key that still worked in Files.
- The toolbar looked at everything that is selected each time the window was drawn, and wrote down all the paths.
- The buttons a newer version adds for new occasions would have been lost.
- Smaller ones in the two dialogs, with a button that is there twice, and with "Restore all items" while a filter is on.

On the screen we looked through the list of commands and searched it, opened the dialog for the keys and the one for the
toolbar, filtered a folder with the bar and jumped to places by letters. F1 opened the documentation.

Not checked yet:

- Taking over keys from a real Files where someone changed some.

## 4. Where it differs from Files on purpose

- Files refuses a key that is taken. GFiles says what it does and offers to change it.
- The buttons for selecting, sorting, the layout and the info pane are always at the end of the toolbar.
- Buttons are moved with arrows in the dialog, not dragged.
- F1 opens the documentation on GitHub.
