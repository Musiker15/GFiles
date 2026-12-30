# Stage 6j: SQLite editor

The parts in Glint's crates are listed in [the patches](glint-patches.md) from 225 on.

## 1. A window for a database

**Edit database** in the right-click menu of a `.db`, `.sqlite`, `.sqlite3`, `.gpkg` and a few more, the pencil in the preview of
one, or the command of the same name. A double-click still starts the program that Windows opens the file with.

- On the left are the tables and views. How many rows a table has is counted one after the other, beside the reading. A
  view's rows are only counted once it is shown, as that can take as long as reading all of it.
- The rows come from the database while you scroll, 200 at a time, so a table with millions of rows opens as fast as a small one.
  A page has 100,000 rows. In a view, or a table without a key that tells its rows apart, it has 10,000 and is read at once.
- A click on a column's name sorts by it, and the bar over the rows filters them: any column or one, eleven tests, or a condition
  in SQL. Enter or the plus keeps a condition and makes room for the next. The database does both.
- On the right is all that is in the selected cell: the whole text, JSON with a line for each part, or the picture. It can be
  saved as a file, bytes as they are.
- `Ctrl+C` copies the selected cells for a spreadsheet, as they are in the database and not as the table shortens them.
- When the window comes to the front, GFiles looks whether another program has changed the database, and reads it again then.
  `F5` does so at any time.

### How it is read

- With the SQLite that is part of Windows (`winsqlite3.dll`), in GFiles' own process on two threads of their own. No program and
  no library comes with it.
- A normal database is opened for reading only. One with a write-ahead log can't be read that way without a file being left beside
  it, so it is opened for writing with every write switched off. A log that another program left stays as it is.
- On a medium that can't be written to, such a database is read as it lies there, and the window says that changes by other
  programs may not be seen.
- The database's own functions, triggers and views can't run anything that SQLite takes for unsafe (`SQLITE_DBCONFIG_DEFENSIVE`,
  and `TRUSTED_SCHEMA` off).
- A question that nobody waits for any more is stopped: scrolling past rows, another table, a filter that goes on.

### What the tests cover

Databases that the tests make with Windows' SQLite: with and without keys, `WITHOUT ROWID`, generated columns, names with quotes
in them, long texts, bytes and texts that aren't valid UTF-8, with a log and without, locked by another connection, and changed
while the window is open. The window is tested with real databases, sorting, filtering, turning pages, copying and saving a cell.

### By hand

- A big database of your own: scroll to the end, sort by a column without an index, and close the window meanwhile.
- One that a program has open, such as a browser's history, and one on a NAS.
- The window in German and in a language that is read from the right, light and dark, and with 200% scaling.
- Windows 10, whose SQLite is older.

## 2. Changing cells and rows

Nothing is written before you save. Until then the changes are only in the window: changed cells have a yellow ground, new rows a
green one, and rows that go are red and struck through. The button to save says how many rows it is about.

- A double-click, `F2` or `Enter` opens a box in the cell. `Enter` takes the text and goes down, `Tab` and `Shift+Tab` go on to the
  next cell and open it, and `Escape` leaves it as it was. A long text, or one with several lines, is changed at the right, and so
  is JSON.
- What is typed becomes a number in a column for numbers, and where a number was. An empty box makes NULL of a cell in a column
  for numbers. The decimals can come after a point, or after the sign of your region settings. Everywhere else the menu has **Set
  to NULL** and **Set to an empty text**, and `Delete` makes NULL of what is selected.
- **Add row** puts a new row at the end, and what isn't filled in there is what the table gives a row by itself. The menu
  duplicates and deletes the rows that are selected, and so do `Ctrl+D` and `Ctrl+Delete`. `Delete` alone deletes them when they
  are selected by their numbers.
- `Ctrl+V` writes what a spreadsheet or another table copied from the selected cell on, and makes new rows of what goes past the
  end. One value goes into every selected cell, and one cell that was copied in GFiles stays one, even with several lines in it.
  Bytes that were copied in GFiles are bytes again. `1.234` from another program is a thousand and more where your region settings
  write it like that, and a decimal otherwise.
- `Ctrl+Z` and `Ctrl+Y` go back and forth, over all tables. **Discard** forgets all of it.
- `Ctrl+S` saves. Closing the window, the main window or an update asks while something isn't saved.

Views, virtual tables such as a search for words, and tables without anything that tells their rows apart can only be looked at. The
same goes for columns the database works out itself. Bytes can be pasted and set to NULL, but not typed. A text that isn't valid
UTF-8 can only be written over as a whole.

Over a database on another computer there is a note that locks can't be relied on there.

### How it is written

- In one transaction, on a connection that is only open for that: all of it or nothing. New rows are written first, then the
  changed ones, and what is deleted comes last, with foreign keys switched on. So a line that you move to another order stays when
  you delete its old one. A row that isn't taken is tried again after the others, so places in a list can move on. Two rows can't
  swap a value that has to be unique in one go. A changed row that is gone or has another key when its turn comes ends all of it,
  and you are told.
- Before that, GFiles compares every row that was changed or is to be deleted with the row you saw, all of it. The number of a row
  alone doesn't tell it, since SQLite gives it to another row once it is free. If another program was there first, nothing is
  written. The window shows what is different and asks whose to keep. Keeping theirs only takes back the cells it is about, or all
  of the row if anything else in it is different too. What is written over is only what was shown.
- A row that breaks a rule of the table is named and shown, with SQLite's words. That is so even if the table says that the new row
  replaces the old one then (`ON CONFLICT REPLACE`), as you wouldn't hear of the row that is gone.
- A database that another program has locked is waited for, 5 seconds. Then the window says which programs have it open.
- If the table itself was changed meanwhile, the changes can't be written any more, and the window says so.
- Before the first time, GFiles makes a copy of the database in `database-copies`, beside its settings. The button with the clock
  puts it back. If the database has more than 1 GB, you are asked about the copy, and if there can't be one you are asked too. A
  copy is deleted after 7 days, when GFiles starts. Of a database in an open [folder with a password](locked-folders.md) there is
  none, since it would lie outside, and you are asked before it is saved without one.

### What the tests cover

What is gathered and taken back, keys of every type, and writing with a log and without: all or nothing after each kind of rule
that is broken, a rule that only shows at the end of the transaction, cells and rows that another connection has changed or
deleted, another row with the same number, rows that wait for each other, triggers that keep a row or end the transaction, a table
that was built anew, a lock that goes away and one that stays, and the copy and the way back, also while another program writes
all the time. In the window: typing, Tab and Escape, a box that is open while the rows are read again, pasting, the menu, long
texts, the questions about conflicts and at closing. 33 faults were built in, one after the other, and each made a test fail.

### By hand

- Change a database that its program has open, such as that of a photo manager you can do without, and look whether the program
  shows it.
- Cells pasted from Excel and LibreOffice, and copied back.
- A database on a NAS or a mapped drive. SQLite relies on the locks of the server there.
- The question about the copy, with a database of more than 1 GB.
