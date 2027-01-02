# Stage 7b: previews

## 1. Copying a picture

- **Copy picture** is in the right-click menu of a picture under **More**, in the row under the preview, and as a button that
  comes with the pointer in the corner of the picture.
- The clipboard gets the picture itself, the way up it is shown. What is see-through stays so in programs that take a PNG.
- Pictures over 67 megapixels are made smaller. Of an animation it is the first picture.
- Photoshop files and EPS drawings have no button. Windows can't read them.

To look at by hand:

- [ ] Paste a photo and a see-through PNG into Word, a chat and Paint.
- [ ] An AVIF on a PC without Microsoft's extensions for it, and a HEIC.
- [ ] The button in a narrow pane, in Quick Look and with the keyboard (`Tab`, `Enter`).

## 2. Changing a text

- **Settings → Layout → Edit text files in the preview**. It is off at first.
- An **Edit** button is over the text then, in the info pane, in Quick Look and in the windows for single previews. `Ctrl+S`
  saves. `Escape` goes to the button that ends it.
- The file keeps its encoding, its line ends, its dates of creation, its rights and its other streams. A new file is written
  beside the old one and takes its place once it is all there, so a power cut leaves one of the two, whole.
- If another app changed the file meanwhile, GFiles asks before it saves over that.
- If a letter doesn't exist in the file's encoding, GFiles offers UTF-8.
- If the file gets another name, the text goes along. If it was moved to another folder, GFiles names that folder and asks
  before it saves there.

These aren't edited, and GFiles says why: files over 4 MB or with more lines than the preview shows, files on servers, in
archives and in folders with a password, files that are read-only or have several names (hard links), and files with bytes that
don't fit their encoding.

GFiles asks about a text that isn't saved:

- when the preview goes to another file,
- when the window closes or goes into the background, when GFiles quits or starts again,
- before an update, which waits if nobody asked for it,
- when the drive is ejected.

To look at by hand:

- [ ] Type something, then shut Windows down. Windows names GFiles and the file. Go back with **Cancel**.
- [ ] The same with the main window in the background and the text in a window of its own.
- [ ] A file in an old encoding and one with `LF` line ends, compared in another editor afterwards.
- [ ] Type in a text on a USB stick and pull it out. **Copy text** gets the text out.
- [ ] Keep a file open in Word or Notepad and change it in both.

## 3. Known gaps

- An update that is installed from one window closes the other windows, also if something isn't saved there. The question says so.
- There is no **Save as**.
