# Stage 6m: the properties window

Two gaps of the properties window that [stage 2b](stage-2b-check.md#4-known-gaps) left open.

## 1. Compatibility settings for all users

- The page **Compatibility** of a program begins with **Settings for**. **Only me** is what it showed before. **All users of this
  PC** shows and changes what Windows keeps for everyone. The two are kept apart, and you can change both before you save.
- Your own settings are saved first. Windows asks for an administrator only if you changed those for all users, and only then.
  If you say no, or it fails, the window stays and says so, and the change is still there to be saved.
- If they were changed somewhere else since the window read them, such as in Windows' own dialog, nothing is overwritten. GFiles
  says so and shows them as they are now.
- Windows keeps them by the path of the program. If you rename the program in the window, your own settings come along as before.
  Those for all users stay with the old name. If you change them in the same save, the new name gets them as the page shows them,
  but without words GFiles doesn't know.
- Words GFiles doesn't know stay, as in your own settings.
- If the settings for all users can't be read, the choice isn't there.

To look at by hand:

- [ ] Set a compatibility mode for all users, agree, and compare with **Change settings for all users** in Windows' own dialog.
- [ ] Set one there and look at it here.
- [ ] Say no when Windows asks. Save again and agree.
- [ ] Change something for yourself and something for all users, and save both at once.
- [ ] The same from an account that isn't an administrator, where Windows asks for a password.
- [ ] A program on a mapped network drive.

## 2. Inheritance of permissions

- **Security → Advanced permissions** has a switch for it: **Inherit permissions from the folder above**. A whole drive has none,
  because there is no folder above it.
- Switched off, the inherited entries become the item's own, and nobody's access to it changes. What is changed in the folder above
  later doesn't come here any more. You can now change or remove these entries like any other.
- There is one exception, and GFiles asks before it saves: if a folder above denies something and the item itself allows something,
  the denial goes first from then on. That is the order Windows wants for an item's own entries.
- Switched on, the entries of the folder above are added and the item's own stay. GFiles asks first, because more people may get
  access. Nothing is taken out, so an entry can be there twice, once as the item's own and once inherited.
- Off and on again before you save is no change.
- GFiles also asks if nobody would have any permission after saving, or only those who get one from the folder above.
- Nothing is written before you save, and nothing at all if the permissions or the inheritance have been changed somewhere else
  since the window read them. GFiles says so and reads them again.
- If you own a file but have no rights to it or its folder, GFiles first gives you enough to see the file and then writes the
  permissions you chose. If that second step fails, the file has its old permissions again, but inheritance is off.
- Some network drives say yes to new permissions and keep none, such as the servers GFiles shows as a drive. GFiles reads the
  permissions once more after saving and tells you if nothing has changed.
- In a folder, whatever inherits from it gets the change too, as with every other change of its permissions. That can take a while
  if there is much in it. A file that was moved there on the same drive may still have the inherited entries of its old folder.
  It gets those of this folder then. Windows does that whenever the permissions of the folder change.

To look at by hand:

- [ ] A folder with files: switch it off, save, and compare with **Advanced** in Windows' own dialog. Then give someone a
      permission in the folder above and see that it doesn't come.
- [ ] Switch it on again and answer the question. Look for entries that are there twice and remove your own ones.
- [ ] A folder with many thousands of files.
- [ ] A folder on a network share, also one you opened with another account.
- [ ] An item that belongs to someone else: the switch is gray.
