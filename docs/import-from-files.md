# Taking over tags and settings from Files

If you used [Files](https://files.community) before, GFiles can take over your tags, which items have them, and most
of the settings both apps have. It offers this once, at the first start that finds Files on the PC. Later it is under
Settings, Advanced, "Take over from Files".

The dialog shows what it found before anything happens. You can leave out the tags or any group of settings, and
unfold a group to see each value as it is now and as it would be. Nothing changes until you press "Take over". Tags
and settings then each have an Undo.

## What comes along

**Tags.** Each tag becomes a label with the same name and color. Files can give an item several tags, GFiles one label
and any number of tags without a color, so the first tag of an item becomes its label and the others become tags of
the same name. A click on the label in the sidebar finds both.

- The labels GFiles has already stay, and an item that has a label keeps it. Importing twice adds nothing twice.
- An item you moved outside of Files is found by the number NTFS gives it. An item that has lost its tag gets nothing,
  even if Files' list still names it. An item that is gone gets nothing either.
- If its drive isn't connected, the tag waits and appears when the drive is back.

**Pinned folders.** Both apps show what is pinned to Windows' Quick access, so they are there already.

**Settings**, in five groups:

| Group | What it covers |
| :--- | :--- |
| Appearance | Theme, the material behind the window, its colors, the picture behind it, font, toolbar and its buttons, keyboard shortcuts, filter bar, the buttons for tab actions, the Shelf and running operations, the Shelf itself, status bar and how it counts items, size of the rows, info pane |
| Files and folders | Hidden items, system files, files starting with a dot, extensions and the warning when one changes, asking before something goes to the Recycle Bin, thumbnails, the formats of dates and sizes, opening with one click, check boxes, selecting by hovering, what a double click on empty space does, new tabs, going up, the entries of the context menu, folder aliases |
| Layout | The default layout, sorting and grouping with their directions, groups by year, month or day, whether folders or files come first, a layout for each folder or one for all, columns with their order and width, columns as wide as what is in them, the sizes of the grid, the list and the cards |
| Sidebar and home page | Width, whether the sidebar is open, which sections and widgets show, which sections are folded |
| Starting and closing | Bringing tabs back or opening pages you chose, two panes in new tabs, running on when the window is closed, the icon in the notification area |

**Layouts of single folders.** A folder you sorted, grouped or showed another way in Files looks the same here, with its
columns in the same order.

- A folder that already has a layout of its own in GFiles keeps it.
- One you moved outside of Files is found by its number, as with tags. One that is gone is left out.
- GFiles remembers up to 500 folders. The import only fills the free places, and the dialog says how many folders
  didn't fit.
- The widths of the columns stay behind, because GFiles keeps one width per column for all folders. The columns
  for Git come along. In GFiles the columns layout goes with the tab from folder to folder, so a folder that Files showed that
  way opens like any other.
- The path and the cloud status are columns that Files hides in most folders, whatever their layout says. You can add
  them to a folder with a right-click on the list's header.

If Files shows all folders alike, it doesn't use the layouts it still has of single ones. They aren't ticked then.

These layouts share an Undo with the settings. It leaves a folder alone if you changed it in the meantime.

Some of the settings work a little differently here:

- Files can open things with one click for touch alone, which is what it begins with. GFiles makes no difference between
  a finger and a mouse, so one click only comes along if Files does it with a mouse.
- The code editor for folders comes along if GFiles knows it: Visual Studio Code, Cursor, Zed and Antigravity. The
  sign-in to GitHub doesn't, because GFiles leaves signing in to Git.
- The formats of dates and sizes only come along if you chose one in Files.
- Groups by date begin with the newest in GFiles and with the oldest in Files. Files' order only comes along if you
  chose it there, and for folders with a layout of their own.

## What stays behind

The dialog lists the settings you changed in Files that GFiles has no counterpart for. Some examples are folder aliases,
colors and the background image. Acrylic becomes Mica, which is the closest GFiles has. Open tabs and the history
aren't imported either. A keyboard shortcut or a toolbar button for something GFiles can't do stays behind, and the
dialog says so. Files keeps its language where only Windows gets at it, so you choose that under
Settings, General.

These settings of Files are planned for [stage 3](roadmap.md#stages): folder aliases, two panes in every new tab, and
the buttons for tabs and running operations.

A few won't come, because GFiles works differently there:

| Setting in Files | In GFiles |
| :--- | :--- |
| Alternate data streams in the lists | The properties of a file show them, on a page of their own |
| Smooth scrolling | Lists follow the wheel or the touchpad at once |
| Search in natural language | Search is by name, content and [filters](features.md) |
| Size of the thumbnail cache | GFiles uses the thumbnails Windows keeps, and a small cache in memory with a fixed limit |
| Direction in which the mouse wheel goes through the tabs | The wheel doesn't switch tabs |
| One click in the columns view | A click on a folder always opens it in the next column |
| Size of the items in the columns view | Columns and details share one row height, which is that of Files' details |

## If the tags or the layouts can't be read

Files keeps the lists of tagged items and of folders with a layout in a part of the registry that only Files itself can
see. GFiles asks Windows to run `reg.exe` with Files' view of it, which works while Files is running and needs no
administrator rights. A policy or an incomplete installation can get in the way. The dialog says so then, and the
settings still come.

Files' own export works in that case, and also for moving to another PC: in Files, open Settings, Advanced and export
the settings, then pick the ZIP file with "Choose Files' export…". On another PC, a tag only comes along for an item
that has the same path there and still carries it.

## What happens to Files

Nothing. GFiles only reads: Files' settings files, those lists, and the tag on each item. It changes none of them, ends
no process, and doesn't download files that are only in the cloud. You can go on using both apps. Tags you add in one
later don't show up in the other.
