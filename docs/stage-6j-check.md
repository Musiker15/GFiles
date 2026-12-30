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

Nothing is written yet. Changing cells and rows, your own SQL and changing tables are the next parts.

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
