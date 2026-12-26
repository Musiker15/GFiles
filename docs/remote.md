# Remote connections

GFiles has two kinds of connections. [Servers and clouds](#servers-and-clouds) open like a drive or a folder: SFTP, FTP, WebDAV, Google Drive, OneDrive and Dropbox. A [Windows share](#a-windows-share-smb) opens at its own path.

## Servers and clouds

**Connect to a server or cloud…** is in `Ctrl+K` and in the menus of the sidebar's empty part and of its sections **Network** and **Cloud drives**. You say what to connect to and how to sign in, and GFiles tries it before it saves anything. Then the connection is in the sidebar. A click connects it and opens it, and its menu disconnects, changes or removes it.

It shows up as a drive, with the letter you choose or the last free one, or as a folder in `GFiles` in your user folder. Every program can open and save files there while it is connected. A connection ends with GFiles.

The first connection installs two programs from the dialog: [rclone](https://rclone.org/) (MIT), which speaks to the servers, and [WinFsp](https://github.com/winfsp/winfsp) (*WinFsp - Windows File System Proxy, Copyright (C) Bill Zissimopoulos*), the driver that shows them as a drive. Windows asks for an administrator for the second. More about both is in [Tools](tools.md).

| | Sign in with |
| :--- | :--- |
| SFTP | a password, a key file (OpenSSH's, or a `.ppk` of PuTTY's), or a key of the SSH agent. If the agent has many keys, choose the file with the public key, because a server stops after a few wrong ones |
| FTP | a password, with TLS unless you switch it off |
| WebDAV | a password. For Nextcloud and ownCloud the address of the page is enough. An app password works too, and with two-factor sign-in it has to be one |
| OneDrive, Dropbox | your browser |
| Google Drive | your browser, and a [client ID of your own](#google-drive) |

**What is saved.** The name, the address and the user name are in `connections\connections.json` in GFiles' data folder. The password, or the token of a cloud, is in a file of the connection's own there, encrypted with a random key that Windows' Credential Manager keeps. rclone can't read a `.ppk`, so GFiles puts the key from it in there too. If you change the file, choose it again. Removing the connection deletes all of it.

**The server's key.** GFiles keeps the key an SFTP server shows at the first connection. If it is another one later, GFiles doesn't connect and shows the new key's fingerprint. Accept it only if you know why it changed.

**Files on the way.** A file you open is copied to this PC, up to 10 GB in all, and what you save goes to the server a second later. If the server is gone at that moment, the file waits here and goes there at the next connection, which GFiles then makes by itself at its start. It asks before you disconnect, remove a connection or close GFiles while files are on their way. The copies are deleted when you disconnect, and otherwise at the next start.

**Who sees it.** Only your account can open the drive or the folder, not the other accounts on this PC.

### Google Drive

Google wants every person to connect with a client ID of their own. You need one only once:

1. Open the [Google Cloud console](https://console.cloud.google.com/), sign in, and make a new project. Its name doesn't matter.
2. Look for **Google Drive API** at the top, open it and choose **Enable**.
3. Open **Google Auth Platform**, choose **Get started**, and fill in a name for the app and your e-mail address. For the audience, choose **External**.
4. Under **Audience**, choose **Publish app**. Without this step, Google ends the sign-in after seven days.
5. Under **Clients**, choose **Create client**, then the type **Desktop app**.
6. Copy the client ID and the client secret into GFiles.

While you sign in, Google says that it hasn't verified the app. That is the one you have just made: choose **Advanced** and go on.

## A Windows share (SMB)

**Add a remote connection** (in `Ctrl+K`) takes a share's address, a name for it, a user name and a password. GFiles signs in to the share with Windows' own SMB client, the one File Explorer uses, and then the share is a folder like any on this PC: at its own path (`\\192.168.1.6\share`), read and write, with copying, moving, renaming, deleting, previews, thumbnails, search and every app's Open. The right-click menu of the share's folder has **Edit the connection…** and **Remove the connection…**. GFiles' sidebar doesn't list connections yet.

The address can also be the server alone (`\\192.168.1.6`, or just `192.168.1.6` or its name). The connection then opens on the folders the server shares, and each opens with the same user name and password. A share with a connection of its own goes by that one. The shares themselves are added, renamed and removed on the server.

The sign-in has no drive letter and no place in File Explorer, and Windows doesn't restore it at the next logon: GFiles signs in again the first time it lists, opens or changes something there in a session. The user name is in GFiles' settings; the password is in Credential Manager (`dev.musiker15.gfiles/remote/<id>`). With neither, Windows signs in as you, or with what it already keeps for that server. A NAS's own account can be written `NAS\name`. Removing the connection signs out of it, and so does changing its user name or password, so the next use signs in as it says now.

### When Windows won't open a share

GFiles carries on where Windows' SMB client stops, on every Windows version, without changing Windows' settings. These apply to any `\\server\share` GFiles opens, pinned, typed or a connection's:

-   **Sign in right there.** A share that wants a user name and password (one with no connection yet, or whose password GFiles keeps no longer works) opens on a page that says so, with **Sign in…**. That's the connection dialog, made for the share or the one it has: saved, the share opens, and GFiles signs in by itself from then on. A share that knows your account but doesn't let it in offers **Sign in as someone else…**; a locked, turned-off or expired account is said as such.
-   **A refused password isn't tried again** on every folder GFiles opens: GFiles waits until the user name or password changes, since a NAS may lock an account after a few wrong ones.
-   **Another account on the same server.** Windows lets a session reach a server with one account at a time, so a share that File Explorer (or a mapped drive) already reached as someone else would open as that account. Windows tells servers apart by the name they're reached by, so GFiles signs in through an address the server's name has (`\\nas\photos` is opened as `\\192.168.1.6\photos`) and opens the share there, as the connection's account. A connection is for its share by any name of its server.
-   **Guests only, or no signing.** A server that lets in guests only (refused by Windows 10 and 11 Pro and Enterprise, and by every edition since Windows 11 24H2), or one that doesn't sign what it sends (required since 24H2), is said as such, with what helps: an account on the server to sign in with, or SMB signing turned on there.
-   **A sleeping NAS.** Once a share has opened, GFiles notes its server's address and, on this PC's network, its network card (in `shares.json` in GFiles' data folder). When the server later doesn't answer, GFiles says so within about a second (in a tab, a sidebar row or for a path typed in the address bar), where Windows would wait half a minute or more. It offers **Wake** (a Wake-on-LAN packet) and opens the folder as soon as the server answers, checking every few seconds for ten minutes.
