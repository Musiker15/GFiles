# Privacy

GFiles collects nothing about you. It has no telemetry, no ads and no account, and its developer receives no data from it.
What it knows about your files stays on your PC.

## When GFiles goes online

| When | Where to | What is sent |
| :--- | :--- | :--- |
| Looking for a new version, at the start and every hour. The copy from the Microsoft Store doesn't, as the Store updates it | GitHub | a request for the file that names the latest version. GitHub sees your IP address and the version you run |
| You install one of the [tools](tools.md) some features use | GitHub, or winget if the download fails | a request for that download |
| You clone, fetch, pull or push a Git repository | the server of that repository | what Git sends, with the sign-in Git has for it |
| You install an [extension](extensions.md) from its address on GitHub, or look for its update | GitHub | the name of the repository |
| You run a command of an extension that may talk to servers | the servers that were listed when you installed it | what the extension sends |
| You use a [connection](remote.md#servers-and-clouds) to a server or a cloud, or one connects at the start as you chose | that server, or Google, Microsoft or Dropbox | the sign-in, and the files and folders you open and change |
| You install WinFsp for the first of these connections or for a [folder with a password](locked-folders.md) | GitHub | a request for that download |
| You open **Devices on the network**, or search there again | the devices in your own network | the question Windows sends to all of them about what they are, as for **Network** in File Explorer |
| You open a network folder or a [remote connection](remote.md) | that server | what Windows sends to open it, with the user name and password you gave |

**Settings → Info** turns the search for new versions off. A link, such as the one from a photo's place to
OpenStreetMap, opens in your browser once you click it. Pictures from the web in a Markdown file aren't fetched.

These services have privacy policies of their own, for example
[GitHub's](https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement).

## What GFiles keeps on your PC

- Settings, tags, open tabs and lately used folders are in `%APPDATA%\dev.musiker15.gfiles` and
  `%LOCALAPPDATA%\dev.musiker15.gfiles`. The [portable GFiles](portable.md) has them in its own folder.
  The copy from the Microsoft Store has them in the folder Windows keeps for it, and they go when you uninstall it.
- Passwords of Windows shares are in Windows' Credential Manager. Those of connections to servers and clouds are in an
  encrypted file in GFiles' data folder, and Credential Manager has its key. Copies of files you opened through such a
  connection are there, not encrypted, until you disconnect or GFiles starts the next time.
- Of a [folder with a password](locked-folders.md) GFiles keeps neither the password nor the names in it. What Windows and
  other programs can keep of an open one is on its page.
- While GFiles copies or moves files itself, it writes down in `%LOCALAPPDATA%\dev.musiker15.gfiles\copies` which ones
  and how far it is, so that it can go on after a crash. The file goes with the end of the copy. Nothing is written down of
  copies from or to a folder with a password.
- Before GFiles writes to a [SQLite database](stage-6j-check.md) for the first time, it puts a copy into its data folder,
  not encrypted, and deletes it after 7 days. The SQL you ran on a database is there too until you clear the history. Of a
  database in a folder with a password there is neither.
- With [instant search](instant-search.md) turned on, a Windows service keeps an index of the names, sizes and dates of the
  files on your drives. It doesn't read what is in them, and answers only your account and administrators.
- When something in GFiles crashes, it writes the time, the message and the place in the code to `panics.log` in its data
  folder. It sends that nowhere. You can put it into a report yourself.

The two folders stay when you uninstall GFiles. Delete them to remove everything it kept.

## Changes and questions

This page changes together with GFiles, and its
[history](https://github.com/Musiker15/GFiles/commits/main/docs/privacy.md) shows each change. Ask questions in an
[issue](https://github.com/Musiker15/GFiles/issues), or use a [private report](security.md) if it is about a security
problem.
