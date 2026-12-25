# Stage 5c: servers and clouds

Stage 5c added **Connect to a server or cloud…** for SFTP, FTP, WebDAV, Google Drive, OneDrive and Dropbox. How it is
used is on the page about [remote connections](remote.md#servers-and-clouds). `fg-remote` starts
[rclone](https://rclone.org/) for each connection and has it show the server through WinFsp. The list and the dialog are
in `fg-shell` (`connections/`), and the rows of the sidebar in `fg-views`. Glint's crates changed in
[patch 122](glint-patches.md).

## 1. What is kept safe

- Passwords and tokens are only in rclone's own encrypted settings. Their key is a random one in Windows' Credential
  Manager. Neither appears in a command line.
- rclone answers GFiles on an address of this PC alone, with a name and a password made anew at each start.
- The key an SFTP server shows at first is kept. With another one GFiles doesn't connect until someone accepts it.
- Only the account that connected can open the drive or the folder.
- rclone and WinFsp come from their releases on GitHub. Both have a pinned SHA-256, and WinFsp's setup is checked again
  right before Windows runs it.
- rclone ends with GFiles, even when GFiles crashes.
- To sign in to a cloud, GFiles opens the browser itself. One started by rclone would end with it.
- A change of the server, the folder or the password is tried beside the saved connection. The saved one stays as it was
  until the change has worked, and no waiting file goes to another server than it was meant for.

## 2. Checked

The tests of `fg-remote` that need more than Rust are `#[ignore]`d. The CI job **servers** installs rclone and WinFsp and
runs all of them: signing in to SFTP, FTP and WebDAV servers, a wrong password, a changed server key, a lost key of the
settings, reading, writing and renaming on a drive and in a folder, and a file saved while the server was gone, which
arrives at the next connection. The window tests go through the dialog, the sidebar and removing a connection.

Not checked yet:

- Signing in to Google Drive, OneDrive and Dropbox with a real account.
- Deleting in a connection that is shown as a folder.
- FTP with TLS, and a real Nextcloud.
- The setup of WinFsp started from the dialog, on a PC where Windows asks for an administrator.
- The dialog in Arabic and with a screen reader.

## 3. On purpose

- Only the first window connects. Another window sees the drives and folders like every program does.
- GFiles doesn't change the settings of an rclone that is already on the PC, and doesn't read them either.
- A connected drive has no Recycle Bin, as no network drive has one. Windows asks before it deletes there.
- GFiles reads no icons out of the programs there and asks no file for its tags on its own, as each would be downloaded.

## 4. Known gaps

- What changes on the server by another way shows up after a minute, and in the clouds after up to five. `F5` doesn't
  make it faster.
- A file that another program is still writing when the connection ends goes to the server as far as it was written. GFiles
  asks before, but can't wait for the program.
