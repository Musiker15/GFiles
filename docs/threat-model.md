# Threat model

What GFiles has to keep safe, from whom, and why we think it does. [security.md](security.md) describes the single parts.
To report a problem, see [SECURITY.md](../SECURITY.md).

## What has to hold

1. A file you only look at, unpack or convert can't run code of its own or write outside the folder you chose.
2. GFiles does nothing with more rights than your account has, unless Windows asks you first.
3. Only a program signed with GFiles' key gets installed as an update.
4. Passwords and keys you give GFiles aren't readable in its settings, its logs or an exported settings file.
5. Without its password or recovery key, nobody can read the files in a locked folder.
6. An extension gets only what you agreed to.

## Where trust ends

| From | To | What comes across | What guards it |
| :--- | :--- | :--- | :--- |
| Files on a disk, a stick or a share | GFiles | Names, contents, archives, pictures, documents | Readers in Rust with limits on size and memory. RAR files are read in a process with few rights. No web view, so nothing in a file runs as a script. [Archives](archives.md#safety), [previews](security.md#whats-in-scope) |
| A SQLite database whose window you open | GFiles | Rows, and the views, triggers and expressions that are part of a database | Windows' own SQLite, in GFiles' process. Extensions can't be loaded, what a database brings along can't call functions that SQLite takes for unsafe, and the preview reads it in a process of its own. [How it is read](stage-6j-check.md#how-it-is-read). Saving runs the triggers of the table, with the same limits. SQL that you paste there reaches no other file: `ATTACH`, `VACUUM INTO` and extensions are refused, and what would delete a whole table is asked about first. Files that you import are read as data only: a text by GFiles, a workbook by the same reader as its preview |
| Extensions | GFiles | Questions and results of someone else's JavaScript | A process with few rights and 512 MB of memory. GFiles checks each question against what you agreed to. [Extensions](extensions.md#what-one-can-do) |
| The internet | GFiles | Updates, extra programs, extensions | HTTPS with verified certificates. An update also needs a signature, and the extra programs from GitHub must match a SHA-256 digest that is built in. [Updates](architecture/updates.md), [tools](tools.md) |
| Servers and clouds | GFiles, through rclone | Lists of files, files, the server's key | TLS or SSH. An SFTP server's key is remembered, and another one later stops the connection. rclone listens on this PC only, with a random password. [Connections](remote.md) |
| Shares of other computers | GFiles, through Windows | Files. Windows asks for the name and the password in its own window | GFiles never sees the password. An address with anything but a server and folders is refused |
| The address bar | Programs on this PC | The line that was typed | Only what you type and send with Enter starts something, never a link or a copied path. Programs come from `PATH` and Windows' list of apps, never from the open folder |
| Your account | An administrator | Changing an owner, compatibility settings for all users, installing WinFsp or instant search | Windows asks each time. The helper takes one narrow task and checks it again. [Security](security.md#whats-in-scope) |
| Programs of your account | An open window of GFiles | What `gfiles` asks: open folders, select files, say what is open | A named pipe for this account alone, and for the same rights. Nothing can be changed through it, and of an open folder with a password it says no name. [The command line](command-line.md#what-it-says-to-whom) |
| Accounts on this PC | The instant search service (LocalSystem) | Searches over a named pipe | Off until you turn it on. It has [a threat model of its own](instant-search.md#threat-model) |

## Who we think of

- **Someone who sends you a file**: a crafted archive, picture, document or file name.
- **Someone who makes an extension** that wants more than it says.
- **Someone on the network** between you and a server, or a server that isn't the one you know.
- **Someone who finds your PC, stick or backup** and wants to read a locked folder.
- **Another account on your PC.**

We don't defend against an administrator of your PC, or against a program that already runs in your account. Such a program
can do all that you can, also without GFiles.

## How the design helps

| Principle | In GFiles |
| :--- | :--- |
| Safe defaults | Instant search, opening folders in place of File Explorer, and extensions are off until you turn them on. FTP uses TLS unless you switch it off |
| Few rights | GFiles runs as you. The readers of RAR files, the PDF tools and the extensions run with less than that |
| Every access is checked | Each question of an extension is checked when it is asked, with the path as Windows resolves it. Paths from an archive are checked again before anything is written |
| More than one condition | An update needs the right address and a valid signature that names its version |
| Little in common | Each connection has settings of its own, and each profile has its own data |
| Open design | The code, [the format of locked folders](locked-folders.md#the-format) and this page are public. Only passwords and keys are secret |
| Easy to use safely | A changed server key is shown with its fingerprint, and GFiles waits for you to decide |

## Common mistakes, and what is done about them

| Mistake | What is done |
| :--- | :--- |
| Reading or writing outside a buffer, use after free | GFiles is written in Rust. Every `unsafe` block has to say why it is sound, and Clippy enforces that. The reader of RAR archives and the engine of the extensions (C) run in processes of their own |
| Paths that lead out of a folder | Built from safe names, and checked before writing. Links in archives become plain files |
| Zip bombs and other files that take all memory | Limits on size, ratio and memory |
| Slipping arguments into a command | GFiles builds the arguments of `rg` and `fd` itself, from typed options. An archive's path and password reach its reader through a pipe, never a command line |
| Weak or home-made encryption | Published algorithms from known crates, with 256-bit keys, and Argon2id for passwords. Random numbers come from Windows |
| Secrets in the wrong place | Windows' Credential Manager, or a file encrypted with a key that is kept there. GitHub scans the repository for secrets |
| Known holes in other people's code | cargo-deny on every pull request, and Dependabot |
| Mistakes nobody saw | Clippy and CodeQL for changes to the code, tests for features and fixes, and fuzzing for [the index's parsers](fuzzing.md) every week |

## What is left

- The programs aren't code-signed yet, so Windows can't say who made them. GitHub's attestation can
  ([releasing.md](releasing.md#what-a-release-has)).
- Code that takes over the process of the RAR reader or of an extension can still read your files and use the network. It
  can't change your files.
- An open locked folder can be read by every program in your account. What a locked one still shows is in
  [locked-folders.md](locked-folders.md#what-it-protects-from).
- Pictures and most archives are read in GFiles' own process, and so are PDFs that are only shown. The
  [PDF tools](stage-5g-check.md#1-what-a-file-cant-do) read them in one of their own.
- The window for a database reads it in GFiles' own process with a library in C, the one Windows and many of its programs use.
  Windows Update keeps it current.
- The copy GFiles makes of a database before it writes to it for the first time isn't encrypted. It lies in GFiles' data folder
  for 7 days, and every program in your account can read it, as it can the database.
- The SQL that you ran on a database is kept in GFiles' data folder as it was written, with anything you wrote in it, until you
  clear it. Nothing is kept for a database in a folder with a password.
- The fuzz targets cover only the index's parsers, and nobody from outside has reviewed GFiles for security.

This page belongs to the code. Whoever adds something that reads foreign data, talks to a server or asks for more rights
adds it here in the same pull request.
