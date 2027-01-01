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
