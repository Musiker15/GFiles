# Folders with a password

What is in such a folder is encrypted on the disk, the names of the files too. It opens in GFiles with its password, and every program can work in it until you lock it again.

## Using one

- **New folder with a password…** is in the **New** menu and in `Ctrl+K`.
- **Protect with a password…**, in the menu of a folder, makes a protected copy beside it. GFiles reads every file again and compares it, then asks whether to delete the original. Links, tags and extra data streams don't come along.
- A protected folder asks for its password when you open it. While it is open, it is in the sidebar under **Drives**, and in `GFiles\Protected` in your user folder.
- Its menu in the sidebar has **Lock**, **Change password…** and **Remove protection…**. The last one copies everything into an ordinary folder. **Lock all folders with a password** is in `Ctrl+K`.
- All of them are locked when you close GFiles.

**The recovery key.** GFiles shows it once, when the folder is made. It opens the folder in place of the password, and it stays the same when you change that. Put it in a password manager or print it. Without the password and without this key, nobody can open the folder, and GFiles can't help either.

You can copy or move a locked folder like any other, to another drive, a stick or a cloud. It opens on every PC with GFiles. Never change or delete single files inside a locked one.

The first folder installs [WinFsp](https://github.com/winfsp/winfsp) (*WinFsp - Windows File System Proxy, Copyright (C) Bill Zissimopoulos*), the driver that lets programs see the open folder. Windows asks for an administrator for it. [Connections](remote.md#servers-and-clouds) use the same one.

## What it protects from

It protects the files on a lost or stolen PC or stick, in a cloud and in a backup, as long as the folder is locked.

It doesn't protect an open folder from programs that run in your account, and other traces can stay on the PC:

- Programs keep lists of recent files, and some write temporary copies somewhere else.
- Windows can keep small pictures of what you look at in File Explorer, and can write memory to its page file.
- Deleting the original doesn't wipe it. Someone with special tools may still find it on the disk until Windows writes over it. A new folder that you fill only while it is protected has no original.
- Someone who sees the locked folder sees which folders are in which, how many files there are, about how large and how old each one is, how long the names are, attributes such as *hidden*, and where two files in different folders have the same name.
- Someone who can write to the locked folder can put an older version of a file, or of a part of it, back in its place. GFiles doesn't notice that.

GFiles itself keeps nothing of an open folder: no names in its history, searches, tabs or recent files, and no previews or tags. Only what you save yourself stays with its name, such as a folder you pin. For the same reason it doesn't open files that are in an archive there, as that takes a copy outside. Extract the archive in the folder instead.

Files without a path, such as an attachment dragged out of Outlook, are first written to the temporary folder of your account and copied into the open folder from there. That copy is deleted but not wiped.

Deleting in an open folder is final, as it has no Recycle Bin.

## The encryption

| | |
| :--- | :--- |
| Contents | XChaCha20-Poly1305 with a 256-bit key for each file, in blocks of 32 KiB. A changed block is noticed when it is read |
| Names | AES-256-SIV |
| Password | Argon2id with 256 MiB of memory, 3 passes and 4 lanes |
| Keys | A random 256-bit key for the folder. HKDF-SHA-256 makes the others from it |

Quantum computers break the methods that exchange keys and sign. None of those is used here. Against a 256-bit key the best known quantum attack still needs about 2¹²⁸ steps, so the folder counts as safe from them. The password is the weaker part: choose a long one.

## The format

This is for whoever wants to read such a folder without GFiles. The code is in `crates/fg-locked`.

- `Locked by GFiles.json` has the settings of Argon2id, its salt and the folder's key, sealed with XChaCha20-Poly1305 under the key made of the password. `Locked by GFiles (copy).json` is the same again.
- The recovery key is the folder's key and three bytes to check it, in Base32.
- `files` has the encrypted files and folders. A name is 16 characters of Base32 made from the name in lower case, by which GFiles finds it, and then the name itself, encrypted.
- A file begins with a mark of 8 bytes and 32 random ones, from which its key is made. Then come the blocks, each with a random nonce of 24 bytes before it and 16 bytes to check it after it. The number of the block is checked too, so blocks can't be swapped.
- A file cut off exactly between two blocks looks like a shorter file.

## Limits

- A name can have up to 133 bytes, which is 133 letters of English.
- There are no links and no extra data streams in it. GFiles tells you what it left out when it protects a folder.
- Open a folder that is in a cloud on one PC at a time. If both change it, the cloud makes a second copy of a file with a name that GFiles can't read and doesn't show. If you remove the protection of such a folder, GFiles tells you about these files and doesn't delete it.
- If the PC loses power while a program writes to a file, the part it was writing can be damaged. GFiles then says that the file can't be read there, and the rest of the folder is fine.
- Only the first window of GFiles opens protected folders.
