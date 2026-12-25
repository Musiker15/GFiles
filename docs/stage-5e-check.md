# Stage 5e: profiles

What they are and what is shared is in [profiles](profiles.md). The list and the dialog are in `fg-shell` (`profiles/`), the
button and its menu in `fg-views`. Glint's crates changed in [patches 129 to 131](glint-patches.md).

## 1. How it works

- A profile is a process with a data folder of its own, chosen before anything reads one. No view, setting or list had to
  learn about profiles, and one can't show what is in another.
- The first profile is what was there before, in the same folder with the same names. Someone who makes no other one has
  the same files as before, and nothing new runs. A start reads one small file more.
- `profiles.json` is read again before each change, and written while holding a name that all of them know, so two windows
  don't undo each other's change.
- An id is made of small letters and digits only. It is part of a path that is deleted with everything in it, so anything
  else is refused where it comes in and again before deleting.
- Deleting takes the folders first and the entry in the list last. When something can't be deleted, the profile stays in
  the list and can be deleted again.

## 2. Checked

The tests make profiles in folders of their own: what a new one takes along, names that are taken, a list that can't be
read, a profile that is open or gone, and pins that Windows doesn't get. Nothing is started in them.

Not checked yet:

- Several profiles over days, with an update installed while two are open.
- The Store's package with several profiles.
- The dialog in Arabic and with a screen reader.

## 3. On purpose

- A profile has no password. It would keep nobody out who can read the files on the disk.
- The first one can't be deleted. Settings can be reset instead.
- Only the first one can start with Windows, so that Windows starts one GFiles and not one for each.
