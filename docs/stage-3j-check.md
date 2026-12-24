# Stage 3j: small gaps

| Where | What is better |
|---|---|
| Settings | The exported file has the look of GFiles too: the home page, the sidebar, the bars, the keys, the themes, the language. An import adds to what is here or takes its place |
| Import from Files | Its settings can be taken back under **Settings → Advanced** for as long as GFiles runs. What was changed since stays |
| Sizes | They have the decimal sign of Windows' region settings: "6,3 KB" in German |
| Search | Text in a library is looked for in all its folders. `label:`, `tag:` and `comment:` narrow the files found by what is in them too |
| Columns view | Folders show the icon that was chosen for them |
| Sidebar | A library's new name shows at once. A drive that never answers has one read waiting on it for each folder, however often you try |
| Home page | It says so when the widgets that are turned on have nothing to show |
| Address bar | "Settings" where they are in front. Hints name the pages of GFiles' settings |
| Comparing folders | The deep comparison leaves out what the lists leave out |
| Properties | Another extension is asked about first, as in the lists. A long path doesn't break after `C:` |
| Permissions | What another program changes while GFiles saves is kept, and GFiles says so. The owner can be changed on a mapped network drive, and a window that was closed too soon stays if that fails |
| Compatibility | A program renamed in the window keeps its settings |
| Album covers | "Remove album cover" leaves songs without one alone |

Glint's crates changed in [patches 98 to 105, and GPUI in G2](glint-patches.md).

## 1. What stays as it is

Four gaps have no good fix. They are in the [roadmap](roadmap.md#what-stays-as-it-is) with the reasons: the rest of Windows'
permissions, covers for WMA, MKV, WebM and MOV, songs with hard links, and labels with a comma in their name.

## 2. Checked

Each rule has a test, but for three that need the screen or the PC's own registry: the line that no longer breaks after `C:`,
the icons in the columns view, and the settings of a program renamed for real.

A review of the whole stage by someone who hadn't written it found fifteen things, all fixed. The ones that mattered:

- A program renamed only in its case lost its compatibility settings, and so did one whose new name was taken back.
- "Add" of an exported file took the toolbar, the start pages and the short names for folders that someone had made here.
- Undo of an import left the first short names for folders gone.
- The icons in the columns view mostly didn't come.
- A search in files with a label stopped at the limit of lines before it got to the files that have it.
- The deep comparison kept its answer when files starting with a dot were switched on or off.

On the screen we exported the settings and added them again, and looked at the address bar over the settings, the icons in
the columns view, the properties of a file with a long path and a home page without widgets. That found three faults, all
fixed:

- Switches that are off could hardly be seen in the settings, in the dark above all.
- The path on the page with the details still broke after `C:`. Text boxes cut their lines apart from other text.
- An exported file said the version of Glint's crates.

Not checked yet: the owner of a file on a real network drive.

## 3. Worth knowing

- The hints that name a page of the settings are right in English and German. The other languages still name Glint's.
- The decimal sign is read once, as Windows' other region settings are: a change shows from the next start.
