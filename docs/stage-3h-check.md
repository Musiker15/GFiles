# Stage 3h: themes, colors and the picture behind the window

| Where | What is new |
|---|---|
| Colors | The eighteen colors Files offers for the window, and themes with one for each of seven parts |
| Themes | Made in a dialog that shows them while you type, saved as a file, taken in from one |
| Picture | Glint's wallpaper is drawn now: behind everything, and blurred under the cards if you want that |
| Material | Mica Alt, Mica, acrylic and thin acrylic |
| Recycle Bin | Its icon stands off a dark window |
| Import from Files | All of it: the material, the colors, and the picture with how it is laid in and how much of it shows |

Glint's crates changed in [patches 93 and 94, and GPUI in G1](glint-patches.md).

## 1. A theme's file

It ends in `.gfiles-theme` and is JSON:

```json
{
  "gfiles-theme": 1,
  "name": "Night",
  "light": { "window": "#320078D7" },
  "dark": { "sidebar": "#80102030", "files": "#101418" }
}
```

The parts are `window`, `address-bar`, `toolbar`, `sidebar`, `files`, `other-files` and `info-pane`. A color is `#RRGGBB`,
or `#AARRGGBB` with how much of it covers what is behind. A part without one keeps its usual color. A file holds nothing
but colors: no path, no picture, nothing that could run. More than 64 KB isn't read.

## 2. What stays readable

Text keeps its own colors, so a theme can make it hard to read. The dialog says so when the contrast is under 4.5:1
anywhere, in the light or in the dark. None of the colors on offer gets there.

## 3. Materials

- Windows 10 draws none, and the first Windows 11 has Mica in place of Mica Alt.
- With "Transparency effects" switched off in Windows, acrylic would be black behind. The window is solid then, as soon as
  it comes to the front.
- A picture lies over the material.

## 4. Checked

Each rule has a test. A start without a picture does nothing for one.

A review of the whole stage by someone who hadn't written it found thirteen things, all fixed. The ones that mattered:

- Mica had never been visible: the kit GFiles draws with filled the whole window under it with an opaque color.
- With a picture and no material, nothing filled the window beside the picture.
- A window that went from acrylic to Mica kept both.
- "Undo" after an import left a theme without a name behind, and an import wrote over a theme called "Files".
- The dialog didn't say so when the names of the tabs in the back can't be read.

On the screen we chose another color, opened the dialog for themes and put a picture behind the window.

Not checked yet: Mica and acrylic, also while the window is moved. They need Windows' transparency effects, which were
off on that PC.

## 5. Where it differs from Files on purpose

- Files has one set of colors for the light and the dark. Here each has its own; an import fills both.
- The picture can't be put at an edge of the window. It is in the middle, as large as it takes.
- A second window has the colors of the first and can't make themes: it keeps no settings.
