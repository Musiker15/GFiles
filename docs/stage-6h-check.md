# Stage 6h: search and preview

The parts in Glint's crates are listed in [the patches](glint-patches.md) from 208 on.

## 1. Dialogs with the older look

**Settings → Advanced → Open and Save dialogs** now covers the dialogs from before Windows Vista too. Installers and older
programs still show them. The switch is off until you turn it on, as before.

- **Browse For Folder**: GFiles shows in its place, with what the program wrote over the tree in the strip at the foot.
- **Open and Save As with the older look**: GFiles opens in the folder that the dialog shows. What the program added to its
  dialog, such as a check box, is in the strip.
- A name you leave as the program gave it keeps the extension that Windows hides. In an older dialog that shows a folder on
  another computer it doesn't: GFiles can't tell which folder that is, and gives the whole path.

Windows' own dialog shows where GFiles can't be sure what the program wants:

- the folder tree begins somewhere else than at the desktop or This PC,
- the tree has no box to type a folder into,
- the program put its own words on the button or hid the box for the name,
- the dialog is the oldest kind, with one list for folders and one for files,
- the program runs as administrator.

A program can grey out OK for folders it doesn't want. GFiles gives it such a folder all the same, just as typing one into
the dialog does, and the program has to say what is wrong.

A dialog that answers nothing for a moment, because it reads a large folder or one on a share, is waited for. Glint gave up
on it after half a second.

### Checked

Most of the tests use real dialogs of Windows on a desktop that nobody sees. The review before the merge found one real
fault: with the dialog in Documents, saving to another folder called Documents could end up in the first one. That one, and
the smaller ones beside it, have a test each now.

### Still to try

- An installer that asks for a folder.
- An older program that opens and saves files, best one with options of its own in the dialog.

## 2. Starting OneDrive

When OneDrive is installed and signed in but not running, its entry in the sidebar says **Off**. The folder opens as always.

- A bar over the folder says that nothing is synced, with **Start OneDrive** in it. The same is in the entry's right-click
  menu.
- Opening a file that is only online says so and offers to start OneDrive, however it is opened: with a double-click, with
  **Open with**, or as an archive. Before, the app for the file reported an error. GFiles asks OneDrive once more before it
  says that, and opens the file if it runs by now.
- Without an account, the entry says **Not signed in**, and a click on it starts OneDrive, which asks for the sign-in itself.
- A personal account and one of a company or a school have an entry each, and each says its own state.

GFiles never starts OneDrive by itself, and reads nothing of an account but where its folder is. There is no such entry where
OneDrive isn't installed or where you hid it in File Explorer. Where a company turned it off, GFiles doesn't offer to start
it.

GFiles asks Windows whether OneDrive takes care of a folder. It looks again each time its window comes to the front, every five
seconds while the bar is shown, and every second while OneDrive starts. If it isn't connected after half a minute, GFiles says
so.

Libraries of SharePoint and Teams that OneDrive syncs under a company's name have no **Off**, as nothing in their entry says that
they are OneDrive's. While an entry says **Off**, its menu has the start and the ways to open the folder, and not the rest of a
folder's menu.

### Checked

The tests connect and disconnect a cloud folder of their own to see what Windows says about it. OneDrive itself wasn't
stopped or started for them.

### Still to try

- Quit OneDrive, look at the sidebar and the folder, start it from there.
- The same with an account signed out, and with a personal and a company account together.
- Open a file that is only online while OneDrive is off.

## 3. Quick search

Quick search lists more than files, in this order: the result of a sum, then up to three programs, three settings and three
bookmarks, then the files. What you start more often from here comes first in its group, unless another one is called exactly
what you typed. Over the Open or Save dialog of another program it finds only files and folders, as before.

- **Programs**: those of the Start menu with their icons, those of the Microsoft Store too. A program is also found by the name
  of its file (`winword`) and by the English name its maker gives it (`calculator`). `Enter` starts it, `Ctrl+Shift+Enter` as
  administrator, and `Alt+Enter` shows its file in GFiles. Of the Store's apps only some can run as administrator, and the line
  below the list says for which that key is there. It works for a program among the files too.
- **Windows settings**: 67 pages of the Settings app, by name and by other words, and the tasks of the Control Panel, which
  Windows names in its own language.
- **Bookmarks** of Edge, Chrome, Brave, Vivaldi and Firefox, by name or server. They are off until you switch them on. GFiles
  then reads the files that hold the bookmarks, no passwords, cookies or history, and keeps them in memory only. It opens
  nothing but addresses that begin with `http://` or `https://`. Firefox writes a change into a file beside its bookmarks first,
  which GFiles doesn't read: a new bookmark is found once Firefox has moved it over, at the latest when it is closed.
- **Sums**: `12*4.5`, `15% of 80`, `100+10%`, `3 GB in MB`, `70 inch in cm`. Decimals are written as on your PC. A result with an
  ≈ is rounded. `Enter` copies it. A percentage is one of what is before it when it is added or taken off (`1000-10%-10%` is 810),
  and a hundredth of the number otherwise (`200/5%` is 4000). `mb` and `gb` are bytes, however you write them. There are no currencies, as that would need rates from the internet.

**Settings → Search → Quick search also finds** has a switch for each of the four.

How often you start a program or a setting from quick search is kept in `started.json` with GFiles' other data. Bookmarks and sums
aren't in it. The lists of Windows are read a few seconds after the start, if quick search has a key, and again when it opens and
they are older than a minute.

Text that filters files (`ext:pdf`), a path, or a single letter finds files only. A text that looks like a date (`2026-12-30`) isn't a
sum.

The highlighted row stays with what it shows when something else is found later, so `Enter` never starts another program than the
one you see.

### Checked

The tests ask Windows for its real lists, but start nothing from them. The window is tested with a made-up PC: the order, the keys,
the switches, what is kept and what isn't. Reading a database is tested while another program holds it open, and nothing is
left beside it.

### Still to try

- Start a program, a Store app, a page of Settings and a task of the Control Panel.
- `Ctrl+Shift+Enter` on a program, with **Yes** and with **No**.
- Bookmarks of your own browser, with the browser open and closed.
- A scaled screen: whether the icons are sharp.

## 4. Previews of mails, databases and notebooks

All three are read by the process that reads documents. It runs at low integrity, so it can read your files but not change
them, it can't start other programs, and a file that crashes it doesn't take GFiles down. The previews work in the pane and in
Quick Look, and in archives too.

- **Mails** (`.eml`, and Outlook's `.msg`): who sent it, to whom and when, the subject, and the text with its headings, lists,
  tables, links and pictures. Pictures from the internet aren't loaded, as that would tell the sender that you opened the mail.
  A line says so when there are some. A click on a link shows where it leads before the browser opens it, with a host in other
  letters as it is really asked for (`xn--…`).
- **Attachments** are above the text, each with its size. A click opens a copy, and you can drag one into a folder. The copy is
  marked as from the internet, so Windows warns you before a program in it runs. The one you open is read-only, the one you
  drag out isn't. A program that is named like a document has a warning sign. With more than 50 attachments the rest is
  counted. There are no copies of a mail in a folder locked with a password, as they would be on the disk unlocked.
- **SQLite databases** (`.db`, `.sqlite`, `.sqlite3`, `.gpkg` and a few more): each table and view with its number of rows, and
  the first 1,000 rows as a table. One that can't be read says why, and the others are still there. GFiles only reads, and
  leaves no file beside it. A file that is called `.db` but is no database, such as `Thumbs.db`, is shown as before.
- **Jupyter notebooks** (`.ipynb`): the text, the code and its output, with the pictures in it. **Tree** and **Text** are
  still there.

### Limits

- In a few of Outlook's mails the text is only there as formatted text (RTF). The preview says so then.
- Of an encrypted mail you see who sent it and the subject. Its text is still sealed, in an attachment such as `smime.p7m`.
- While a program has a database open, its latest changes can be in a file beside it, which GFiles doesn't read. The preview
  says so, but not for a database in an archive.
- A table with very many rows has no number when counting would take too long.

### Checked

Tests read mails with text, HTML, pictures, attachments and mails in mails, in several encodings, and broken ones. The databases
are made with Windows' own SQLite, and read while another program holds them open. The windows are tested with made-up files,
clicks, drags and links among them.

### Still to try

- Mails saved from your own Outlook and from another mail program.
- An attachment: open it, and drag it to the desktop and into another program.
- The database of a program that is running.
- A notebook with charts.

## 5. Instant search for the portable GFiles

**Settings → Search → Read the drives while GFiles runs**, in the portable copy only.
[Portable GFiles](portable.md#instant-search-without-the-service) says what it does and what still needs the service.

The process gets the rights of your account and no others. GFiles talks to it over a pipe with a random name that takes your
account alone, and checks that the process it started is the one that answers. Further windows find the same pipe and check that
it belongs to this copy's `glint-index.exe`. If the service of an installed copy starts or goes while GFiles runs, the two
take over from each other.

### Checked

What it read on two PC drives was compared with the service's index and with a plain walk through the folders. The numbers of
files and folders were the same, but for those in folders that the account can't open. The tests rename, move and delete files and
folders while it reads and after that, close a folder to the account and open it again, and end the process.

### Still to try

- The portable copy on a PC without administrator rights.
- From a stick: how long the first run takes, and whether the stick can be ejected right after GFiles is closed.
- **Keep it for the next start**, and the start after that.
- The portable copy started as an administrator, and by a second account of the PC.
- A second window: search as you type has to work there too.
- The portable copy beside an installed one with instant search on: Settings has to show the service's drives.
