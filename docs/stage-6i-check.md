# Stage 6i: platform

The parts in Glint's crates are listed in [the patches](glint-patches.md) from 220 on.

## 1. RAR archives without UnRAR

RAR archives are read with [rars](https://github.com/bitplane/rars) in place of RARLAB's UnRAR. It is written in Rust and has
an open source license, which UnRAR's isn't. The switch is Glint's, and so are most of its tests.

- The reader runs where UnRAR did: in a process of its own that can't change your files or start other programs, and may use
  11 GB of memory. Only a file with a dictionary of 4 GB comes near that: its window takes up to 6 GB while it grows.
- What GFiles could read before, it still reads: RAR 4 and 5, solid, split into parts, and with a password.
- A symbolic link in an older RAR opens as a small file that holds where it points. It couldn't be read before.
- A later part of a split archive lists the files that go on in it when the first part isn't there, and says why they can't
  be read. The list was empty before.

### Measured

147 crates from crates.io, 21,497 files and 881 MB, packed three ways with WinRAR 7.30. The times are the median of three
runs that read everything, on the development PC. The files and bytes were the same each time.

| Archive | UnRAR 7.1 in GFiles 0.4 | rars 0.13.6 |
| :--- | ---: | ---: |
| Compressed | 5.2 s | 0.75 s |
| Solid | 2.6 s | 0.53 s |
| Stored | 12.3 s | 0.33 s |
| Only its list (compressed) | 0.08 s | 0.03 s |

These are the two libraries alone, without the process around them. Glint measured a solid RAR 5 that took 40% longer than
with UnRAR, so there are archives that are slower now.

### Review

A fresh reviewer read the change for errors, unusual archives and missing tests, and compared it with UnRAR on damaged
archives. Everything that came out right had the same contents. It found these, which are fixed:

- An archive packed with a dictionary of 4 GB was refused as a zip bomb. One with 5 GB of data opens now.
- A file that can't be read, such as one that begins in a missing part with a password or a link to nothing, took the files
  after it along.
- A date at the end of time ended GFiles, and a set of old parts with odd names was listed forever.
- A password with an umlaut didn't open archives made before RAR 3, which wrote it in the code page of the PC.
- A set whose name has half a character pair didn't find its next part.
- An archive with 20,000 damaged files took a minute and a half. Reading stops after a thousand of them.

`crates/glint-core/src/archive/rar/crafted.rs` makes such archives byte by byte.

### Still to try

- Your own RAR archives, old ones and some with a password among them.
