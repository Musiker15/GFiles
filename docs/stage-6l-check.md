# Stage 6l: what had no date yet

What is in Glint's crates is in [the patches](glint-patches.md), from 253.

## 1. MSI packages and locked drives

- **MSI packages.** A right click on a single `.msi` has **Install package**. **Repair package** and **Uninstall package** are
  there too if Windows says that the product in this package is installed. A package of another big version of the same
  program is usually another product to Windows, so it only has the first. One of a small update can be the same product: then
  all three are there, and Windows' installer says so if it needs the package it was installed from. Everything after that is Windows' installer with its own windows, its questions and its
  administrator prompt. Nothing is done silently. If reading the package takes longer than 80 milliseconds, the menu opens
  without those two rows and has them the next time. They can be switched off in **Settings → General → Customize the context
  menu**. The command palette has all three for any package.
- **Drives locked by BitLocker** say **Locked** where the space would be. Every way to open one leads to Windows' window for the
  password: the sidebar, the home page, the address bar, a new tab, Back, or a folder deep inside. Only one such window is open for each
  drive, and the place you asked for last opens. When it closes, GFiles looks whether the drive is open and goes there, unless
  you have gone somewhere else in that tab. A folder that is only read again asks for nothing and says that it is locked. So
  does a locked drive without a letter, one mounted in a folder, or one of another computer: Windows' window isn't for those. If it was unlocked in File Explorer, GFiles notices once you open it.
- **Tabs from the last time** on a drive that is locked don't ask for the password at the start. They show your profile
  folder, a notice says why, and the next start tries again.
- **Not included:** locking a drive again, and patches (`.msp`).

To look at by hand:

- [ ] A stick with BitLocker: plug it in, look at the sidebar and the home page, open it, type a wrong password, close the
      window, open it again and type the right one.
- [ ] Open a folder on it from the address bar while it is locked.
- [ ] Open it in a new tab, and from the menu of the drive in File Explorer.
- [ ] Open it, go somewhere else, pull it out, plug it back in and press **Back**.
- [ ] Pull it out while Windows asks for the password.
- [ ] A small MSI package: install it, look at the menu again, repair and uninstall it.
- [ ] An MSI package from the internet: Windows warns about it as it does in File Explorer.
