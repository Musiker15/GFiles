# Stage 3e: keys, toolbar and commands

Every command now has a name, and the keys, the toolbar, the settings and the import all go by it. The table is in
`crates/fg-shell/src/commands.rs`. Where Files has the command, it is called what Files calls it. Glint's crates changed
in [patches 75 to 77](glint-patches.md).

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
  itself, such as Alt+F4.
- A key that edits text, such as Ctrl+V, works for a command only while the list has the keyboard. In a box it still
  edits.
- Ctrl+1 to Ctrl+9 and Alt+1 to Alt+9 belong together and stay as they are.
- Only what differs from the first keys is saved. A name or a key in the file that makes no sense is passed over, so a
  broken file locks nobody out.

## 2. Speed

The toolbar asks for all of its buttons at once what they can do, so what is selected is looked at once for each change.

SPEED

## 3. Checked

A test goes through the list of [Files' actions](feature-parity.md) and fails if one is neither in the table nor left
out with a reason. Another one gives every key there is to a few commands in turn and sees that no key ends up with two.
For the rules above the rule was broken on purpose to see its test fail.

REVIEW

Not checked yet:

- Any of this on the screen.
- Taking over keys from a real Files where someone changed some.

## 4. Where it differs from Files on purpose

- Files refuses a key that is taken. GFiles says what it does and offers to change it.
- The buttons for selecting, sorting, the layout and the info pane are always at the end of the toolbar.
- Buttons are moved with arrows in the dialog, not dragged.
- F1 opens the documentation on GitHub.
