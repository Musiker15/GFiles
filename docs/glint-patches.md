# Patches to Glint

GFiles builds on [Glint](https://github.com/shadijhade/glint) and keeps Glint's crates unchanged, with the
exceptions listed here. Every patch is small, has its own commit, and is offered upstream where it would help Glint
too. When upstream is merged, this list is the checklist of what to carry forward.

## Crate patches

| # | Crate | File | What | Why | Offered upstream |
|---|---|---|---|---|---|
| 1 | glint-core, glint-explorer | `host.rs` (`identifier`, `set_identifier`), `platform/launch.rs` (`prefix_for`, `mutex_name`, `window_title`) | `set_identifier` lets an embedding app name its data folders; its single-instance mutex and listener title carry that identifier instead of `Glint` | Without it fg-app writes into Glint's `%APPDATA%` folder and hands its folders to a running Glint | not yet |
| 2 | glint-kit | `theme.rs` (`TokenHook`, `set_token_hook`, `apply`) | `apply` passes its tokens through a hook an app sets, after `Tokens::new` and before `over_picture` | `apply` rebuilds the tokens on every light/dark or accent change, so an app's palette would be lost without a way in | not yet |
| 3 | glint-core, glint-explorer | `host.rs` (`prefix_for`, `instance_prefix`, `temp_dir`, `package_info`), `archive/extract.rs`, `archive/image.rs`, `media_tools.rs`, `postscript.rs`, `versions.rs`, `core_bridge.rs`, `platform/launch.rs` | Everything named outside the app's folders takes the instance prefix ("Glint" for Glint's own copies): the `%TEMP%` folder, the app name the registry verbs and saved credentials are keyed by | Glint sweeps `%TEMP%\Glint\archives` at every start: a second app sharing it deleted copies the other had just handed to a program, and in release builds its verb repair could remove Glint's entries | not yet |
| 4 | glint-views | `components/file_list/cells.rs` (`row_height`, `set_row_height`), its readers in `file_list/*.rs`, `testing.rs` | The file list's row height is a process-wide value an app can set, read every frame like the RTL mirror; Glint's default stays 2 rem | Files' details rows are 36 px by default, Glint's 32 px, and the height was a constant | not yet |
| 5 | glint-views | `components/file_list/cells.rs` (`set_selection_pill`, `selection_pill`), `testing.rs` | Selected rows can carry `WinUI`'s accent pill (3 x 16 px, radius 1.5) at the reading start; off by default | Files marks the selection with the pill, and its hover and selected fills are the same colour, so without it a selection reads as a hover | not yet |
| 6 | glint-views | `components/address_bar/mod.rs` (`show_navigation`, `FieldLook`, `set_field_look`), `field.rs` | The address bar can leave Back, Forward, Up and Refresh to the app, and draw its field with the app's height, corners and width; crumbs, the edit box, the search box and their keys stay | Files draws its own 36 x 32 navigation buttons left of the omnibar, and the bar's crumb type is crate-private, so it can't be rebuilt outside | not yet |
| 7 | glint-win | `shell.rs`, `shell/home.rs` (`Pin`, `pinned`), `shell/item.rs` (`each_in`) | The folders pinned to File Explorer's Quick access, in its order, the Recycle Bin among them | `home::items` mixes pinned folders with what was used lately, and leaves out what has no path; Files' sidebar and home page show the pins alone | not yet |
| 8 | glint-kit | `theme/size.rs` (`Corner`, `set_corners`), one use in glint-views' `file_list/cells.rs` | `RADIUS_ROW` and `RADIUS_SHEET` are names for a radius an app can set; Glint's stay 6 and 10 px | `WinUI`, and so Files, has 4 px on rows and 8 px on what floats | not yet |
| 9 | glint-kit | `actions.rs` (`bindings`, `set_app_bindings`), read by glint-views' `command_bar/menus.rs`, `menus/spec.rs`, `palette/commands.rs`, `palette/commands/files.rs`, `tab_strip/mod.rs`, `dialogs/shortcuts.rs` | An app can put its own keys over `BINDINGS` and leave some out; menus, tooltips, the palette and the shortcut sheet read the table that results | Files' keys hold where the two differ, and a second `bind_keys` would leave Glint's keys in every menu | not yet |
| 10 | glint-explorer | `explorer/beside.rs` (new), two lines in `explorer/mod.rs`, `ClosedTab` in `explorer/model.rs` and `explorer/tabs.rs` | The second pane's tab can be taken off the screen, kept, and shown again; it can trade places with the first one's, and comes back with a closed tab | In Files each tab has its own two panes; Glint's second pane has tabs of its own and stays when the first one's change | not yet |
| 11 | glint-views, glint-explorer | `menus/mod.rs` (`Open::selected`), `menus/running.rs`, `explorer/select.rs` (`select_again`) | A command chosen in a menu acts on what was selected when the menu opened | The actions read the selection when they run: a copy that ended while the menu was open selected what it brought, and Delete deleted that | not yet |
| 12 | glint-kit, glint-views | `actions.rs` (`leave_out`, `is_left_out`, `of_the_app`, `offer`, `offered`), read by `palette/commands.rs` and `palette/commands/groups.rs` | An app can name the actions and palette commands it doesn't answer, which the palette then leaves out, and the palette offers the actions the app added, with a key or without | The palette offered "Edit sidebar" and "Move the preview to the sidebar", which do nothing here, and commands for the tabs of the pane with the keyboard, where a tab here has its own two panes; it left out Files' own commands | not yet |
| 13 | glint-views | `components/copy_queue/mod.rs` (`Progress`, `progress`, `hang_from`), `is_open` no longer for tests only | The queue's panel can hang from a height the app sets, without Glint's pill; the app shows the progress on a button of its own | Files has a status button at the end of its navigation bar, and the pill would be a second one | not yet |
| 14 | glint-explorer | `explorer/tabs.rs` (`close_pane`) | Closing a pane ends the comparison of the two | It stayed on, and the next second pane opened with it, identical files hidden | not yet |

`locales/de.po` also has one block of our own texts, each marked `#: crates/fg-*`. It is written by hand:
`i18n.mjs update` would rewrite every source reference in the file.

## GPUI patches

Changes to the GPUI copy Glint vendors under `vendor/`. Kept apart because they belong to a third project.

| # | Crate | File | What | Why | Offered upstream |
|---|---|---|---|---|---|
