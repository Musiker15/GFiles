# Stage 7d: search

## 1. Without accents

- `resume` finds `résumé`, and `muller` finds `Müller`. It works in the search box, in quick search and when you filter a folder
  by typing.
- An accent that you type counts: `résumé` doesn't find `resume`.
- `*` and `?` work as before, so `resume*` finds `Résumé 2026.pdf`.
- `ß` and `æ` are letters of their own. `strasse` doesn't find `Straße`.

## 2. Drives that aren't connected

- Switch instant search on with an external drive connected, then eject the drive. Search from the home page.
- The results include the files of that drive. Over them it says, for example, *E: not connected, indexed Yesterday 23:13*.
- Quick search says the same in its last line, if a file of the drive is in its list.
- Connect the drive again, and the search runs again without the note.
- A drive is left out while another one has its letter. A search of one folder leaves it out too, and so does a search that has
  to read the files, such as `width:>1000`.

## 3. Everything

- **Settings → Search → Search with Everything** shows while Everything runs. Under it you can read which drives it answers for, or
  why it can't be asked.
- Version 1.5 is needed. With 1.4, Settings says that it is too old, and GFiles searches without it.
- Folder sizes come from it only if *Index folder size* is on in its own options.
- Where instant search is on, that is asked first, and Everything for the other drives. Settings says so.
- Close Everything and search again: GFiles goes on with its own index or without one.

## 4. To look at by hand

- [ ] The three parts with the service of this version, after **Update** in Settings.
- [ ] An external NTFS drive that is ejected, and one that is pulled out.
- [ ] Everything 1.5 with and without *Index folder size*.
- [ ] Names with accents in Everything, also names from a Mac.
- [ ] The notes over the results in a narrow window.

## 5. Known gaps

- There was no Everything on the PC this was built on. GFiles was tried with a stand-in that speaks the same protocol.
- A service from an older GFiles or from Glint finds names with accents only as they are typed, and doesn't search drives that
  aren't connected.
- Of two drives that used the same letter, only the one seen last is searched.
- The index of an external drive is kept until instant search is turned off. Every account that may use instant search can
  search the names in it.
- A file on a drive that isn't connected can't be opened. GFiles then says that it isn't there anymore.
- A drive that was pulled out without ejecting it can have an index that is half an hour older.
- `é` also finds another accent on the same letter, if the name comes from a Mac and has its accents as characters of their own.
- Tags and comments are found only with the accents they have.
- Everything finds `ø`, `ł` and `ı` only as they are typed. What it leaves out in its own options is missing, and a search
  with filters alone takes longer with it.
- The programs and settings that quick search offers are still looked for as they are typed.
