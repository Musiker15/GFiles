# Archives

GFiles opens archives like folders: zip, 7z and RAR archives, cabinets (`.cab`), tar archives (plain, or compressed as `.tar.gz` or `.tgz`, `.tar.xz`, `.tar.bz2`, `.tar.zst` and `.tar.lz4`), and single compressed files (`.gz`, `.xz`, `.bz2`, `.zst`, `.lz4`). Press `Enter` on one (or double-click it, or middle-click to open it in a new tab), and its folders show in the list or the grid like any others, in either pane and in any tab. Go into its folders, go back up out of it, and use Back, Forward and the address bar as anywhere else: the path goes on into the archive, as in `C:\Downloads\photos.zip\2024\summer`, and the archive shows in the address bar with an archive icon. Type or paste such a path and it opens; tabs in archives come back at the next start. An archive inside an archive opens the same way (`backup.zip\old\photos.7z\2019`).

You can also [change what is in](#changing-an-archive) a zip, a 7z and a tar. All other archives are **read-only** inside: New folder, Paste, Rename and Delete are greyed out, and their keys only say why. Cut, Move to other pane and Open in Terminal are greyed out in every archive.

## Archives by other names

Many files are zips inside:
-   Word, Excel and PowerPoint documents (`.docx`, `.xlsx`, `.pptx`, and their macro and template kinds), and OpenDocument files;
-   Java and Android packages (`.jar`, `.war`, `.apk`, `.aab`);
-   NuGet packages, VSIX extensions, Python wheels, EPUB books, MSIX and AppX packages and Firefox add-ons;
-   KMZ and 3MF files.

`Enter` still opens them in their app. Right-click **Open as archive** to look inside, read-only, like any zip, or **Extract here** to unpack one into a folder next to it.

### Installer packages

Windows Installer packages (`.msi`) and merge modules (`.msm`) are archives by another name too: `Enter` runs the installer, and **Open as archive** shows what it installs, laid out as the folders it installs into: `Program Files (x86)\Contoso\app.exe`, `Windows\System32\…`. Windows' standard folders are named as they are on a 64-bit PC, the top of the listing standing for the system drive (`System64Folder` is `Windows\System32` and `SystemFolder` is `Windows\SysWOW64`; your own folders, such as AppData, Documents and the Start menu, go by their names). **Extract here** unpacks that tree into a folder next to the package, as an administrative install would, and nothing in the package runs.

The package's own tables say where each file goes (Directory, Component, File) and which cabinet holds it (Media): a cabinet stored in the package, or a `.cab` next to it. Files of an uncompressed installation source are read from next to the package, where its source tree puts them. A file whose cabinet or source file isn't there says so. Patches (`.msp`) and transforms (`.mst`) hold changes to a package rather than files, and say so. A package found by its bytes under another name opens too, but other compound files (old Word and Excel documents are) don't. Ten packages from the development PC's Package Cache were checked: every file still installed from them (2,858) extracts to the same bytes as the installed copy, at the same path.

GFiles goes by a file's first bytes, not its name. A renamed zip (`data.bin`), or a zip inside a zip under another name, opens all the same once a path goes into it: through Open as archive, a path you type or paste, or a tab that comes back. GFiles reads the first 4 KB of the file to tell, and only after the path has failed as a folder, so plain folders aren't slowed down.

## Tar archives and compressed files

-   **A plain `.tar`** keeps no list of its entries: each file has a header just before its data. GFiles reads them header by header and skips the data in between, so a tar opens nearly as fast as a zip.
-   **A compressed tar** (`.tar.gz` and the others) has to be decompressed from start to end to find those headers. GFiles does that once, the first time it's opened, and then keeps its list of entries in memory like any archive's. When that takes more than a moment, a notice says how far along it is, with **Stop**. Selecting one over 64 MB doesn't read it: the info pane gives its size and says that opening it reads it whole.
-   **Getting a file out** of a compressed tar means decompressing everything stored before it, as in a solid 7z, so a selection is extracted in one pass, in the order stored.
-   **A single compressed file** opens as a folder holding the one file it unpacks to: `app.log.gz` holds `app.log`. An `.xz` file says how big that is in its index, and `.zst` and `.lz4` files usually do in their headers. A `.gz` or `.bz2` file doesn't, so GFiles decompresses it once to find out, with the same progress and Stop. **Extract here** writes the file next to it, as `gzip -d` would, and keeps the compressed one.
-   **What a tar holds.** Files and folders, with long names (GNU tar's, and POSIX's PAX headers), sizes past 8 GB and exact times. A symlink is extracted as a small file holding where it points, as zips' links are, and a hard link as a copy of its target. Sparse files and files split across tar volumes are listed but can't be extracted, and say so. Devices and pipes are left out.
-   **By their bytes here too.** A `.gz` that holds a tar opens as a tar, and a `.tar.gz` that isn't compressed opens as a plain tar.

## What works in an archive

-   **The list and the grid**, with names, uncompressed sizes, dates, and every folder's total (sort by size works). Hidden and system items stay hidden unless you show them, as on disk.
-   **Previews.** Text and code are read straight out of the archive (only the start of the file). Pictures, videos, sound and PDFs are shown from a temp copy of the one file, extracted when you select it. Quick Look (`Space`) the same. An archive previews as a summary: how many files and folders it holds, and how big they are once extracted (a big compressed tar that isn't open yet, only its size).
-   **Thumbnails** in the grid (and the list's small ones) are made from temp copies too. In a solid 7z, where getting at a file means decompressing everything before it in its block, the pictures on the way are kept as well, so one read serves the whole screenful. Programs and shortcuts keep their type's icon: nothing is unpacked only for one of theirs.
-   **Opening a file** (`Enter`, Open with…, Open with your editor) extracts it to a temp copy and opens that. The copy is read-only, so an app that edits it says so instead of saving changes that would go nowhere.
-   **Copying out.** **Copy** (`Ctrl+C`) extracts the selection, folders with what's in them, and puts the copies on the clipboard, to paste here or in File Explorer. **Copy to other pane** extracts the selection and copies it into the other pane's folder. **Dragging** items out extracts them and drags the copies (as copies, never a move). Every copy goes through Windows' own file engine, so progress and *Replace or Skip* are Windows' own, and a big extraction shows its progress and can be stopped. Each copy keeps the date it has in the archive.
-   **Name search** (`Enter` in the search box) searches the archive's folders from its list of entries, with the same rules as everywhere else.
-   **Folder sizes and the disk usage map** come from the archive's own list of entries, at once.
-   **Live.** An archive that changes on disk while it's open (a download finishing, a backup tool rewriting it) is read again.
-   **Extract here** (right-click an archive on disk) extracts all of it, with every check below, straight into a new folder next to it named after it (`photos` for `photos.zip` or `photos.tar.gz`, `photos (2)` if that's taken). It shows its progress and can be stopped; stopped or failed, the folder goes. Files that can't be extracted are left out and named.
-   **Compress to** (right-click files and folders on disk) writes a zip, 7z, tar.gz or tar.zst next to them, named after the first one: with the files' dates, zip64 only for a zip's entry that needs it, junctions and symlinked folders not followed. Progress and stopping work the same; a file that can't be read is left out and named. `Ctrl+Z` takes back either. **With options…** also asks for the name, how hard to pack, a password and the size of parts.

## Changing an archive

In a zip, a 7z and a tar (plain, or compressed as `.tar.gz`, `.tar.xz`, `.tar.bz2`, `.tar.zst` or `.tar.lz4`) you can delete, rename one item at a time, make folders, paste, and drop files on any folder.

-   **Files are copied into an archive, never moved.** The originals stay where they are, even when you cut them or hold `Shift` while you drag.
-   **Deleting asks first.** An archive has no Recycle Bin, and `Ctrl+Z` doesn't take a change to an archive back.
-   **When a name is taken** you choose: **Replace**, **Replace if newer**, **Skip** or **Keep both**. What is replaced is gone for good. A folder whose name is there goes into that one.
-   **The old archive stays until the new one is done.** GFiles writes a new archive beside it, reads its list back and only then puts it in the old one's place. **Stop**, a failure, or another program that writes to the archive meanwhile leaves the old one as it was. That needs room for a second archive on the drive.
-   **What stays is copied as it is packed.** In a 7z, only a block that loses an entry is unpacked and packed again. A compressed tar is unpacked and packed again as a whole, so a big one takes a while.
-   **An archive with a password** can be changed once you have typed it. New files get the same password, also when you deleted all the others first, as long as GFiles stays open.
-   **Two changes at once** are made one after the other.

Two things GFiles doesn't change, so that nothing goes that you can't see: a file whose name is there twice for Windows (`README` and `readme`, or two names with signs that Windows takes in none), and an archive with something in front of it or behind it, like the program of a self-extracting zip or a second tar. If the archive file has a second name as a hard link, that one keeps the old content.

These can't be changed: RAR, cabinets, installer packages, single compressed files, archives in parts, archives in other archives, and files that are a zip by another name, such as `.docx`, `.jar` and `.apk`.

## How it's packed

A zip, a 7z and a tar.gz are packed on every core, at a priority below the rest of the PC's work. Files on a hard disk, a USB stick or a network drive are still read one at a time, as those get slower otherwise.

| Format | How the work is shared | **Fast** / **Normal** / **Small** |
| :--- | :--- | :--- |
| zip | A file up to 4 MB is packed whole by one thread. A bigger one is cut into blocks of 1 MB that end in a sync flush, so together they are one ordinary Deflate stream | Deflate 1 / 6 / 9 |
| zip with a password | A file up to 16 MB is packed and encrypted by one thread; bigger ones are packed on one core | the same |
| 7z | Each file is a block of its own, so that a damaged spot costs one file. Bigger files are cut into chunks of LZMA2 | LZMA2 1 / 6 / 9, with a dictionary of 1 / 8 / 64 MB |
| tar.gz | The tar is cut into blocks of 1 MB as in a zip, and is one ordinary gzip | Deflate 1 / 6 / 9 |
| tar.zst | On one core: ruzstd knows one level | one |

A 7z packed hard takes much memory per thread, so there are never more threads than fit into half of what is free.

**Parts.** A zip or a 7z can be split into files of a fixed size, `name.7z.001` and so on, which are the archive's bytes cut up and nothing more, as 7-Zip writes them. There are 9,999 at most. An archive that fits into the first part is an ordinary file. A part never goes over a file that is there, and when packing fails or is stopped, all parts go. Opened from the first part, an archive says which part is missing or hasn't the size of the others. Inside another archive it can't be opened.

**Passwords of a zip.** Programs don't agree on how letters like ä or é in one are read, and 7-Zip opens no zip with such a password. The dialog doesn't take one for a zip. A 7z has no such trouble.

**Unpacking.** A zip, and a 7z with several blocks, is unpacked in shares by several threads. Everything else is unpacked by one, which hands files up to 1 MB to others to write.

## How it's read

A zip keeps a list of its entries at its end, the central directory, and a 7z has one in its header. That list is all GFiles reads to show an archive: names, sizes, dates and attributes, with nothing extracted. It's read once, into a tree of folders kept in memory while the archive is in use (the archives used most recently, up to three million entries in all), and every folder in it lists from there in a fraction of a millisecond. The archive is read again when its size or date changes.

-   **zip** is read with [zip](https://github.com/zip-rs/zip2) (zip-rs), the maintained successor of the original crate, which is fuzzed and spots overlapping entries. It reads the central directory a few bytes at a time with a seek between, which takes 150 ms for 50,000 entries straight from the file, so GFiles reads the end of the file once and serves those reads from memory: 13 ms. Names in UTF-8 (flagged so or not) are read as such; older ones are in your PC's OEM code page, as File Explorer and 7-Zip read them. Dates come from the NTFS or Unix timestamps when the zip has them, else from its local date and time. Methods: stored, Deflate, Deflate64, BZip2, LZMA, XZ, PPMd, Zstandard (method 93, as WinZip and Python 3.14 write it, and its old number 20), and the old Shrink, Reduce and Implode.
-   **7z** is read with [sevenz-rust2](https://github.com/hasenbanck/sevenz-rust2), the maintained fork of sevenz-rust, hardened against crafted headers. Methods: LZMA, LZMA2, PPMd, BZip2, Deflate, LZ4, copy, and the BCJ, BCJ2, ARM and Delta filters, and Zstandard as 7-Zip ZS and NanaZip write it, which GFiles decodes itself (after any of the filters but BCJ2), checking each file's CRC32.
-   Both are pure Rust. zip-rs's and sevenz-rust2's Zstandard is C, so GFiles decodes Zstandard zip entries and 7z blocks itself with [ruzstd](https://github.com/KillingSpark/zstd-rs), a pure Rust decoder:
    -   frame by frame, skipping skippable frames, and checking each frame's checksum and the entry's CRC32;
    -   with windows of at most 256 MB. zstd's own levels use 8 MB or less, and only `--long` goes past 128 MB.
-   **tar** is read by GFiles itself rather than with the [tar](https://github.com/alexcrichton/tar-rs) crate, which reads a GNU long name or a PAX header into memory at whatever size it says it is.
-   **Compressed streams** are decompressed in pure Rust too: gzip by [flate2](https://github.com/rust-lang/flate2-rs) on [zlib-rs](https://github.com/trifectatechfoundation/zlib-rs), xz by [lzma-rust2](https://github.com/hasenbanck/lzma-rust2), bzip2 by [bzip2](https://github.com/trifectatechfoundation/bzip2-rs) on libbz2-rs-sys, Zstandard by ruzstd and LZ4 by [lz4_flex](https://github.com/PSeitz/lz4_flex). These were in the build already for zip-rs, except lz4_flex.
    -   Several gzip members, bzip2 or xz streams, or Zstandard or LZ4 frames one after another (as pigz and `zstd -T` write them) read as one file.
    -   Their checksums are checked. A tar's checksum is the stream's, at its very end, and covers every file in it: the first read of a compressed tar goes on past the tar's end to check it before anything is listed, and a single compressed file is always read to its end.
-   **RAR** (RAR 4 and 5) is read with UnRAR, RARLAB's own library (C++, version 7.1, built from [unrar_sys](https://github.com/muja/unrar.rs)). It runs in a process of its own (`GFiles.exe --rar-worker`), and only ever tests files there: it decompresses each, checks its checksum and hands the bytes over, without writing a file or making a link itself. Names are made safe by GFiles as for any archive.
    -   A solid archive is one block, read through in order like a solid 7z.
    -   Volumes are followed: `photos.part2.rar` opens the set from `photos.part1.rar` (`.r00` from `.rar`), and a file that goes on into a volume that isn't there says so.
    -   Password-protected files show a lock; an archive whose names are encrypted too says so when it's opened.
    -   Hard links and file copies read their target's bytes; RAR 5's symlinks are small files holding where they point. An older RAR's Unix symlink keeps its target as its data, which UnRAR passes on only to make the link, so it says it can't be read.
    -   Each listing, and each read of one or more files, starts a worker, which ends with it. Before the worker opens the archive it lowers itself to low integrity: Windows lets it read your files but not change them. It can't start other programs, is held to 5 GB of memory, and ends with GFiles. If UnRAR crashes, the archive is reported as damaged and GFiles keeps running. GFiles checks what the worker sends as it does any archive's data.
    -   The archive's path and password go to the worker through a pipe, never on its command line, which other programs can read. The password is encrypted on its way there.
    -   Starting a worker adds about 35 ms (a debug build on the development PC).
    -   The damaged-archive tests flip and cut RAR 4 and 5 archives byte by byte, as for the others, and haven't made UnRAR crash.
-   **Cabinets** (`.cab`), Windows' own format for drivers, updates and what MSI packages install, are read by GFiles itself. A cabinet's folders are compressed streams, and the cab crate decompresses one from its start for every file it reads, which is quadratic for the thousands of files in an MSI's cabinet; GFiles reads each folder once, front to back, for everything wanted from it. Methods: stored, MSZIP (Deflate, by flate2) and LZX (by [lzxd](https://github.com/Lonami/lzxd), pure Rust); Quantum, from the 1990s, is listed but not read. Each data block's checksum is checked when it has one. Of a set split across several cabinet files, what's whole in one reads; what goes on into the next, or comes from the one before, says so. Nine cabinets from Windows itself (stored, MSZIP and LZX: 483 files, 75 MB) extract byte for byte as Windows' own `expand` does.

Names are made safe for Windows once, as the tree is built: characters Windows doesn't allow become `_` (as 7-Zip does), trailing dots and spaces go, device names such as `CON` get a `_` in front, and `.`, `..`, empty parts, leading slashes and drive letters are dropped. What's listed is exactly where an entry would be extracted to. When names clash (ignoring case, as Windows does), the later entry wins, as extracting them in order would, and a folder wins over a file.

## Safety

-   **No zip slip.** Every extracted path is built from those safe names below the folder it's extracted to, and checked once more before anything is written. Links in an archive are extracted as plain files.
-   **The download mark stays.** What comes out of an archive that Windows marked as downloaded, extracted, copied, dragged or opened, is marked as the archive is. So Windows asks before such a program runs, and Office opens such a document in Protected View. **Unblock** the archive first, and what comes out of it has no mark. A USB stick in FAT32 or exFAT can't keep one either.
-   **Zip bombs.** Each entry is cut off at the size the archive declares, and one that holds more (or less) fails. An entry that would expand more than 1,000 times over what's stored of it is refused once it's bigger than 64 MB (deflate tops out near 1,032 times, so real files don't come close). A zip whose entries share compressed data, the overlapping-entries bomb, lists but doesn't extract. An extraction that wouldn't fit on the drive, with 1 GB to spare, doesn't start. An archive inside an archive opens up to 4 GB. Archives with more than two million entries don't open.
-   **7z headers.** A 7z's list of entries is usually compressed itself. GFiles reads how big it says it unpacks to before reading it, and refuses one over 512 MB, so a crafted few-kilobyte header can't take all the memory.
-   **Tar headers.** Every header's checksum must add up. A GNU long name over 64 KB or a PAX header over 1 MB is refused: a crafted tar can say one is gigabytes long.
-   **Streams.** A compressed tar or file read whole (to list it, or to find its size) is stopped as a bomb once what comes out passes 64 MB at more than 1,000 times what's been read. xz and Zstandard streams that need more than 256 MB of memory to decompress are refused.
-   **Cabinet blocks** hold at most 32 KB once decompressed, and one that comes out bigger or smaller than it says is damage.
-   **What happens on its own stays small.** A thumbnail extracts at most 64 MB (counting what comes before the file in a solid 7z block), and a preview at most 1 GB; past that the preview says so, and nothing is extracted until you open or copy the file.
-   **Password-protected entries** show a lock, and their preview (and Quick Look) asks for the password: zips with ZipCrypto or AES, 7z's AES, and RAR 4 and 5. A 7z or RAR whose list of files is encrypted too asks when you open it. The password is tried first (on the file's first bytes, or the list of files) and kept only once it opens it, for that archive and [no longer than it's used](#what-gfiles-keeps-of-a-password); the archive is then read again without its locks. It's one password per archive: a file under another one asks again, and the new password replaces the old.
-   **Damaged archives** are an error message, never a crash: every read runs under `catch_unwind`, and the tests flip and cut real archives byte by byte. Once a decompressor reports damage it isn't asked for more (an xz decoder looped forever when it was, on a file with one bad byte).
-   **No archive is changed in place.** Windows' own zip folders accept copies and deletes inside a zip; GFiles' file operations refuse any path that goes into an archive, whatever asks. Files dropped on a zip or 7z go into a new archive written next to it, which takes its place only once it reads back as written, and only if no other program has changed the old one meanwhile.

## What GFiles keeps of a password

-   **It's encrypted while it's kept.** Windows encrypts it, for the running GFiles alone (`CryptProtectMemory`), so nobody can read it in what Windows writes of GFiles's memory to the pagefile or to the report of a crash. It's decrypted only while an archive is read with it, in memory that Windows is asked to keep out of the pagefile, and which is wiped right after.
-   **Its copies are wiped.** On its way from the keyboard to a cipher a password is copied many times: by the text box and its undo, and by what reads the archive. While one is typed or used, GFiles wipes the memory that it gives back, and then the stack that it was read on. The key that a 7z makes of its password goes the same way. The tests look for both in all of the process's memory.
-   **It's forgotten** when GFiles's window closes (also when GFiles goes on in the tray), before the PC sleeps or hibernates, and once nothing has used it for 15 minutes. Reading the archive uses it, and so does playing something from it, or looking at it: it's on screen, and somebody is at the PC. What was read with it goes as well: the archive in memory, and the temp copies of its password-protected files. The archive has its locks again then, and asks for the password.
-   **Thumbnails** of password-protected files don't go to Windows' thumbnail cache, which is on the disk.
-   **What stays:** a file that you opened in another program, or that's on the clipboard, is a copy in the temp folder [as from any archive](#where-the-temp-copies-go), without a password. Temp copies are deleted, not written over. While an archive is being read, its password and what comes out of it are in memory as they are, and what was shown of a file, such as its text, isn't wiped when its preview goes.
-   **A 7z that GFiles makes** has its password hashed half a million times to make the key, as 7-Zip does it. That's what each guess at the password costs.

## Where the temp copies go

Everything extracted lands in `%TEMP%\dev.musiker15.gfiles\archives`:

-   `s<process id>-<time>`: this run's copies, for previews, thumbnails, opened files, archives inside archives, and copies to the other pane on their way (deleted as soon as they're copied). A lock file in it, held while GFiles runs, keeps another running GFiles from deleting it. It's emptied when GFiles closes; what another app still has open stays until the next start. The copies of password-protected files are in a folder of their own in it (`protected`), and go as soon as GFiles forgets the password, but for those opened in another program.
-   `out\<time>-<n>`: copies put on the clipboard or dragged out, which other apps read after GFiles has handed them over (a paste can come long after the copy, even after GFiles has closed). They're deleted once they're no longer on the clipboard: when GFiles next starts, or an hour after they were made, when the next one is. If the clipboard can't be read then, they stay until the next time.

## How fast

Measured in Glint, not yet in GFiles: release build, Intel Core Ultra 7 265K, NVMe SSD, Windows 11, a fresh start for each run (so the archive wasn't in its memory), the preview pane hidden (so nothing read the archive before `Enter`), median of 5 runs, timed by Glint's status bar from `Enter` to the folder on screen:

| Archive | Entries | Opened (on screen) | Of which reading its list of entries |
| :--- | ---: | ---: | ---: |
| A zip of 50,000 files in 4,001 folders | 54,001 | 57 ms | 47 ms |
| The same files in a solid 7z | 54,001 | 60 ms | 52 ms |
| A folder of 500 subfolders in either, after that | 500 | 7.8–8.9 ms | 0.2 ms |

In the grid, a folder of 4 photos inside a zip had its thumbnails 98 ms after opening (extracted, then made by Windows), and from a solid 7z in 279 ms (one read through the block for all of them).

## In the code

-   `crates/glint-core/src/archive/mod.rs`:
    -   where a path goes into an archive (`locate`), and finding one by its first bytes (`sniff`);
    -   the archives read (`opened`, by path, size and date);
    -   the operations the UI calls (`archive_extract`, and for first reads `archive_progress`, `cancel_archive_read` and `archive_peek`);
    -   what `list_folder`, `resolve_path`, `read_text_preview`, `folder_sizes`, `disk_usage`, `find_files` and `thumbnail` ask of an archive.
-   `staging.rs`: the operations a tab runs with progress and Cancel (`archive_stage`, `archive_extract_here`, `archive_compress`, `archive_add`, `cancel_archive_stage`, `archive_unstage`).
-   `read.rs`:
    -   the formats (`Format`: what a name claims, what the first bytes say, the code the UI knows each by);
    -   every format behind one interface (`Source`);
    -   names and dates.
-   `read/sevenz.rs`: 7z: the header check, what each block holds, and a block's entries read in order.
-   `stream.rs`: tars and single compressed files (`StreamSource`); the first read of a whole stream, with its progress, Stop and bomb check (`Scan`); entries read in one pass.
-   `tar.rs`: the tar header walker, with its limits.
-   `cab.rs`: cabinets: the header, folders and files, the block checksum, and a folder's stream decompressed block by block (`FolderReader`).
-   `rar/`: RAR.
    -   `mod.rs`: listing, the first volume of a set, and the passes that read entries, from what a worker says.
    -   `worker.rs`: the worker process: what it is asked, the frames it answers with, and the limits it runs under.
    -   `unrar.rs`: UnRAR itself, which only the worker calls: its DLL interface declared as dll.hpp packs it (unrar_sys's own structs aren't packed, and put fields after the first pointer 4 bytes off).
-   `msi.rs`: installer packages: their tables read with the [msi](https://github.com/mdsteele/rust-msi) crate, the installed tree (`path_of`, with the standard folders' names), where each file's bytes are (`Place`), and reading them from embedded or external cabinets or loose files.
-   `codec.rs`: the codecs by their first bytes, the sizes xz, Zstandard and LZ4 files state, Zstandard frames, fused decoders and the CRC32 check.
-   `tree.rs`: safe names, the folder tree, totals and natural order.
-   `extract.rs`: temp folders and their cleanup, and writing an entry within its declared size.
-   `change.rs`: changing what is in an archive: the plan of what stays, goes, gets another name or is new, and reading the new archive back. `add.rs` (zip), `add/sevenz.rs` and `change/tar.rs` write it.
-   `compress.rs`: Compress to: the archive's file or parts, and writing a tar.
-   `packing.rs` and `parallel.rs`: how many threads pack, and packing on them with the results taken in order.
-   `pack_zip.rs`, `pack_sevenz.rs` and `deflate.rs`: a zip's and a 7z's entries, and a Deflate stream made of blocks.
-   `parts.rs`: split archives: writing the parts, and reading them as one file.
-   `unpack.rs`: extracting a selection, on as many threads as the archive and the drives allow.
-   `passwords.rs`: the passwords kept, what uses them, and forgetting them with what was read (`forget_passwords`). `crates/glint-explorer/src/explorer/passwords.rs` says when, and shows what's locked again. The encryption is `glint-win`'s `security/secret.rs`, and what wipes memory its `memory.rs`.
-   `add.rs` and `add/sevenz.rs`: adding files to a zip or 7z: the entries already there copied as they are stored, the new ones packed as Compress packs them, and the archive's marks merged with theirs.
-   `tests.rs` and `fixtures/` (made with 7-Zip 26.04: encrypted zips and 7z files, a solid 7z and a zip with non-ASCII names, a zip with names in the OEM code page): listings, nesting, previews, staging, zip slip, bombs, encrypted, damaged and real-world archives; tars in every codec (written in the tests), their links, single compressed files, Extract here, stream bombs and Stop; 7z files in Zstandard (alone, after BCJ, after Delta) and LZ4, written by sevenz-rust2 in the tests (with the C Zstandard library, which only the tests build); cabinets with 300 files in an MSZIP folder and a stored one (written by the cab crate in the tests), a damaged block, Quantum; installer packages written with the msi crate (standard folders, "." folders, a loop in the parents, embedded, external and missing cabinets, loose files of the wrong size or missing, a merge module, a patch, one found by its bytes). `cargo test --release -- --ignored --nocapture lists_50000` times a 50,000-entry zip.
-   The RAR fixtures are from [libarchive](https://github.com/libarchive/libarchive)'s tests (BSD 2-clause; made with WinRAR), uudecoded: `rar4.rar` (`test_read_format_rar`), `rar4-encrypted.rar` and `rar4-encrypted-names.rar` (`…rar4_encrypted`, `…rar4_encrypted_filenames`), `rar5.rar` (`…rar5_compressed`), `rar5-solid.rar` (`…rar5_multiple_files_solid`), `rar5-encrypted.rar` and `rar5-encrypted-names.rar`, `rar5-hardlink.rar`, and `rar4-volumes.part1.rar` to `part3` (`test_rar_multivolume_single_file`). The tests check their files against what 7-Zip extracts from them.
-   The cabinet fixtures were made with Windows' `makecab`: `cab-lzx.cab` from `docs\readme.txt` (60 lines) and `config.ini` (40) with `CompressionType=LZX` and `CompressionMemory=21`; `cab-split1.cab` and `cab-split2.cab` from `whole.txt` (exactly 32 KB, one MSZIP block), `noise.bin` (5,000 bytes that don't compress) and `config.ini` with `CompressionType=MSZIP` and `MaxDiskSize=4096`. The tests rebuild the same text to compare.
-   The UI side:
    -   The UI reads a listing's archive (`Listing.archive` in `crates/glint-model/src/entries/mod.rs`: where it is in the path, its format, its entry count, how long reading it took) and the `IN_ARCHIVE`, `ENCRYPTED` and `UNREADABLE` attribute bits of its entries.
    -   `crates/glint-model/src/archives.rs` lists the formats by code, which extensions `Enter` opens and which "Open as archive" offers. `crates/glint-explorer/src/explorer/archive.rs` has copying out (`extracting`, `drag_from_archive`) and opening, and the read-only guards (`read_only_notice` in `explorer/open.rs`) are called from the operations that would write into an archive.
