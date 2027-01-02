# Roadmap

Stages 1 to 6 are built. The last parts of them, 6m and 6n, come with the next version.
[stages.md](stages.md) says what each stage brought, and [features.md](features.md) what GFiles does today.

## Stage 7: what comes next

We compared GFiles with other file managers again at the start of 2027. These are the things we take over, in this order.
Before each one, we check in the code what GFiles already does.

**7a, lists**

- Columns go to another place when you drag their headers.
- A list with many columns scrolls sideways, so each stays wide enough to read.
- A column for the space that files and folders take on the disk.

**7b, previews**

- A button that copies the picture in the preview.
- Text can be changed in the preview. Windows waits with shutting down while something isn't saved.

**7c, folders**

- A color and a sign of its own for a folder.

**7d, search**

- A search without accents finds names with them: `resume` finds `résumé`.
- An external drive keeps its search index while it is unplugged, and the results say how old it is.
- Names and sizes from Everything, if that is running.

**7e, Vietnamese**

- GFiles in Vietnamese. It comes last, when the texts of the other parts are there.

## What is open

- **winget.** Every release opens a pull request there, and Microsoft has to accept the first one.
- **The Microsoft Store.** The [package](../crates/fg-app/msix/README.md) is ready and tried on every pull request. The name is
  reserved. The first submission is made by hand, and Microsoft has to accept it.
- **Code signing.** The releases are unsigned, so SmartScreen warns about the setup. SignPath's program for open source wants a
  project that is better known first, and we can apply again later. The workflow signs with SignPath once its two secrets
  are set.
- **The copies and deletes of other programs in GFiles.** That depends on
  [how many want it](https://github.com/Musiker15/GFiles/issues/96).

If you miss something, [open an issue](https://github.com/Musiker15/GFiles/issues).

Speed comes first throughout. A stage may make GFiles at most 10 % slower than Glint, measured with `scripts/compare.ps1`.
Risky parts get [one more review](../CONTRIBUTING.md#risky-changes) before they are merged.

## What stays as it is

We went through this list on 1 January 2027. Each entry says why it stays.

- **Icon files with a path longer than 259 characters can't be read.** GFiles could read them by itself. But Windows has to find
  the icon again whenever it draws the folder or shortcut, and the call it has for that stops at this length.
- **A picture's title becomes its subject too.** Windows writes both when it is given one. To keep them apart, GFiles would need
  its own writer for every picture format.
- **The Recycle Bin and phones open Windows' properties.** Nearly every page of our window reads a file by its path, and these
  items have none. Little more than name, size and date would be left, and Windows shows those.
- **An item without any list of permissions gets no entries.** Everyone may do everything with it, and the first entry would shut
  all others out. Windows hardly ever makes such items.
- **The inherited permissions can't be thrown away when inheritance is switched off.** GFiles always keeps them as the item's own.
  Without them, one wrong click could lock you out of a whole tree of folders. You can still remove them one by one.
- **The permissions of subfolders can't be reset.** That would wipe what was set by hand in every folder below, and there is no way
  back. Windows' own dialog does it, and the properties window opens that.
- **Only the owner can be changed as an administrator, and only for one item at a time.** A new owner for everything in a folder
  can't be undone either. Once the item is yours, you can change its permissions without an administrator.
- **WMA, MKV, WebM and MOV files get no album cover.** The library that writes our tags doesn't know WMA, MKV and WebM. Each
  format would need a writer of its own, and a mistake in one costs the file.
- **A song with several names on the drive (hard links) gets a new cover under one of them.** GFiles writes a copy and puts it in
  the song's place, so nothing is ever half written. The other names often belong to another program, such as one that still
  shares the song as a torrent, and that needs the file as it was.
- **A click on a label with a comma in its name finds the items that have it as their label, not those that have it as a tag.**
  The service for instant search takes the comma for the end of the name. Glint uses the same service and may have installed
  its own version of it, so a change here would work on some PCs and not on others.
- **The files under a tag need instant search.** Without its index, GFiles would have to read every drive.
- **GFiles and Glint share the service for instant search.** Otherwise every drive would be indexed twice.
- **The import reads the edition of Files used last.** You can still bring in the others through an
  export, and you need that only once.
- **The import leaves out a moved item if Files didn't note its number.** Only the number says which file it was. GFiles would
  have to guess by the name, and could put a tag on the wrong file.
