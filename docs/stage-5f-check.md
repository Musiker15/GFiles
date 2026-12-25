# Stage 5f: extensions

What they can do and how to write one is in [extensions](extensions.md). The crate is `fg-extensions`: the description, the
installed ones, the process with the JavaScript, and the side that answers it. The menus, the palette and the dialog are in
`fg-shell` (`extensions/`). Glint's crates changed in [patches 132 to 134](glint-patches.md).

## 1. How it works

- `GFiles --extension-worker` is one run of one function. It has no variables of the program's, lowers its own rights first
  of all, and is in a job that limits its memory and ends it with GFiles.
- It asks over its two pipes, one question after the other. What it may do is decided in the GFiles that started it, for
  each question, so a mistake in the engine gives nobody more than the questions.
- The script and everything it imports are read by GFiles too, and only from the extension's folder.
- A path is looked at twice: as it is written, and as Windows says where it leads. Files are made with an option that fails
  when there is one.
- What someone agreed to is kept beside the extensions and not in them. The files of an extension can't give it more.
- Nothing runs at a start. The descriptions are read off the window's thread after it is there.

## 2. Checked

- The tests break each rule on purpose: paths that lead out, links, names of devices and streams, files that are there,
  other servers and ports, zips with paths, rights that grew, an endless loop, a stack and a memory that run out.
- The examples are installed and run in a real process.
- In the window: where commands are offered, what they are given, and that nothing is installed before the yes.

Not checked yet:

- A server that sends on to another one. The code asks for each address on the way whether it is allowed, but no test has
  such a server.
- Extensions of other people.
- The Store's package, where the process is started from the package's folder.
- The dialog in Arabic and with a screen reader.

A review found 17 things, and all of them are fixed. The worst: an extension that may write but not read could give a
selected folder the name of one it had made, and then read in it. A new name now moves everything that is known below it.

## 3. On purpose

- No shop and no list of extensions. An address is enough, and nobody could promise that those in a list are good.
- An extension can't delete or change files. What it makes can be deleted by hand.
- No columns, panes or buttons. An extension can't draw, so none can look like a part of GFiles that asks for a password.
- No updates by themselves, as a newer version can be another program.
