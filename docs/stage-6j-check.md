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

## 3. SQL of your own

The tab **SQL** beside **Data** has a box to write in, and under it is what the last statement gave.

- `Ctrl+Enter` runs what is selected, or else the statement the cursor is in. `Ctrl+Shift+Enter` runs all that is in the box.
- While you write, GFiles suggests tables, the columns of the tables that are in the statement, and words of SQL. After a table's
  name or its short name and a point there are only its columns. `Enter` or `Tab` takes a suggestion, and names that need quotes
  get them.
- The result can be selected, copied and looked at like the rows of a table. Up to 100,000 rows or 256 MB are kept of it, and
  GFiles says so if there were more. It can't be changed, sorted or filtered in the window, as SQL does that.
- **Stop** ends what runs, and nothing is changed then. That holds while the copy is made, while it waits for another program, at
  the beginning or at the end, and between two statements too. Closing the window does the same.
- **History** has what was run on this database before, the last 50, and the menu shows 20 of them. It is kept in
  `database-history.json` beside the settings, for the 30 databases used last. **Clear history** empties it for this one. Of a
  database in an open [folder with a password](locked-folders.md) nothing is kept, even if the folder is locked while the window
  is still there. What SQLite puts aside while it sorts stays in memory for such a database, and
  `PRAGMA temp_store` is refused there.
- What you have changed in the tables and not saved isn't in the database yet, so the results don't have it. A line says that.

### What is changed

- Everything that is run together is one transaction. If a statement fails, nothing is changed, and the cursor is put
  before it. `BEGIN` and `COMMIT` in a script are left out for that, so a dump from another program can be run. By themselves they
  would do nothing, and GFiles says so. `ROLLBACK` is refused.
- `PRAGMA synchronous` and `temp_store` at the beginning of a script are set before the transaction, since SQLite refuses them in
  one. If the script fails, the settings it has changed are what they were before.
- `VACUUM`, `PRAGMA wal_checkpoint` and `PRAGMA journal_mode = …` can't be taken back with the rest, so each has to be run by
  itself. From `WAL` back to another mode needs the database for itself, and the window has it open. GFiles says so.
- GFiles says how many rows were changed, and how many more by triggers and foreign keys.
- `DELETE` and `UPDATE` without `WHERE` and `DROP` are asked about first. Of many, six are named.
- A statement with a placeholder such as `?` or `:name` isn't run, as there is no value for it. SQLite would take it for `NULL`.
- The copy from [part 2](#how-it-is-written) is made here too, before anything is written for the first time. What only reads
  needs none, and the database is open with every write switched off until then.
  Only the first copy leads back, whether it was made for SQL or for saving. SQL and saving wait for each other.
- Foreign keys are switched on. `PRAGMA foreign_keys` works at the beginning and at the end of a script, which is where scripts
  that build a table anew have it. In the middle SQLite would ignore it, so there it is refused. If the script fails, or
  doesn't set it at its end, the setting is what it was before.
- `ATTACH`, `VACUUM INTO` and extensions are switched off, and so are the settings that would lead to other folders or let a
  statement write to the list of the tables.

### What the tests cover

Where a statement ends, also in triggers, texts and comments, and which one the cursor is in. What a statement does, with names
that are words of SQL, and what is asked about first. What is run together is all or nothing: a statement that fails, a file on
the way to the copy, and stopping it while the copy is made, while it waits for a lock at the beginning and at the end, between statements and by closing the
window. Foreign keys that are switched at the beginning, in the middle and at the end, rows that go with others, placeholders,
a savepoint that is left open, settings before the transaction and after a failure, what has to be run by itself, and that no statement reaches another file. The limits of a
result, and a file that can't be written to. In the window: running the statement at the cursor, what is selected and all of it,
the suggestions, the questions, the history, the way back after several changes, saving and SQL at the same time, and that nothing
of a database in a folder with a password is kept, even once it is locked. 33 faults were built in, one after the other, and each
made a test fail. Three reviews of this part found faults in stopping, in the settings and in the way back, which are fixed.

### By hand

- A dump of your own with some thousand lines, pasted and run.
- A question that takes long, stopped, and the window closed while one runs.
- The suggestions with a database of many tables, and with a screen reader.

## 4. Tables, columns, files

The tab **Structure** between **Data** and **SQL** shows what a table is made of: its columns with type, key, `NOT NULL` and
default, its indexes, foreign keys and triggers, and the SQL that makes it, which can be copied.

- **New table** is the plus over the list of tables. **Rename** and **Delete** are in the tab and in the right-click menu of a
  table. Indexes, triggers, foreign keys and views that name the table or column are changed with it.
- A column can be added, renamed, deleted and changed: type, `NOT NULL` and default.
- An index is made of the columns in the order in which they are ticked, and can keep each value unique. Indexes and triggers can
  be deleted. For a new trigger there is the tab SQL.
- **Import rows** in the menu over the tables reads CSV and other delimited texts up to 1 GB, and a sheet of an Excel or
  OpenDocument workbook, into a new table or one that is there. GFiles finds out the separator and the types, and shows for each
  column some of what is in it. Names, types and which columns are read can be changed first. A number such as `007`, a code such
  as `1E5` or a long card number stays a text, and `1.234,50` becomes a number where all of the column is written like that. Where
  values look like `1,234`, which is another number here than there, and no other value of the column says which, it stays text and
  the dialog says why. An empty
  field becomes `NULL`. Up to 300 fields of a row can be read.
- Into a table that is there, the rows get the types of its columns. If values would become others by that, such as `007` in a
  whole number or in a type that SQLite doesn't know, like `STRING`, GFiles says how many and asks. If the table leaves rows out by a rule such as `ON CONFLICT IGNORE`, it says how many.
- **Export** writes the rows shown, with their filter and order, or what a statement gave, as CSV, JSON or SQL statements. The file
  is only there once it is whole. What isn't saved yet isn't in it, and GFiles says so. The tab SQL keeps up to 100,000 rows of a
  result, and an export of one that had more says that rows are missing.
- **Check the database** asks SQLite whether the file is in order, and counts rows that point to others that aren't there.
  A foreign key that leads to no key is among the findings. **Make the database smaller** gives back the room that deleted rows have left.
- **New → SQLite database** in a folder makes an empty one, whose name can be typed at once. It is in the toolbar, the
  right-click menu, **New item** and `Ctrl+K`.

### How it is changed

- Each change is a transaction of its own and is done at once, not with `Ctrl+S`. What is changed in the rows has to be saved or
  discarded before. The copy from [part 2](#how-it-is-written) is made here too, before anything is written for the first time.
- SQLite can't change a column's type, `NOT NULL` or default. GFiles makes a new table with the new column, copies the rows, checks
  that there are as many as before and that the values of the changed column are the same, gives it the old name and makes the
  indexes and triggers again, as SQLite's documentation has it. At the end it checks the foreign keys, the views, and that the
  table differs in nothing but this column. If anything isn't as it should be, nothing is changed.
- Deleting a table can delete or change rows of other tables whose foreign keys say so. GFiles names those tables and asks.
- If values would become others in the new type, such as `007` in a whole number, GFiles says how many and names one, and asks.
- A table that GFiles can't make anew without losing something is left alone, with a message. That goes for virtual tables and
  tables whose SQL it doesn't understand completely, and for a key that would become the number of the row, as `TEXT PRIMARY KEY`
  does as `INTEGER`.
- If another program has changed the table, index or trigger since it was shown, nothing is changed or exported.
- One thing is done at a time: a change, an import, saving or SQL. **Stop** ends it, and nothing is changed then. Closing the
  window does the same with what writes.
- An import is all or nothing. The message names the row that doesn't fit, counted as a spreadsheet does.

### What the tests cover

The structure of tables with keys, foreign keys, generated columns, `STRICT` and `WITHOUT ROWID`, names in quotes and comments in
the SQL. Every change, with its indexes, triggers and views, a table that is made anew and what stops that, values that would be
others, a change by another program, a lock, and stopping. Reading files with every separator, quotes, line breaks in a field,
numbers with a comma, a row that is too short and one that doesn't fit. Writing the three formats, and reading them again. Checking
and making smaller. In the window: the dialogs and what they refuse, the menus, import from a CSV and from a workbook, export of a
table, of filtered rows and of a result, the questions about the copy and about values, a folder with a password, one thing at a
time, and closing while a change waits.

### By hand

- A table of your own with some hundred thousand rows, whose column gets another type.
- A CSV from Excel, from your bank or from another program, and its sheet as a workbook.
- An export opened in Excel, and the SQL run in another program.
- A database that its program has open, while a table of it is renamed.
- The dialogs with a screen reader and with the keyboard alone.
