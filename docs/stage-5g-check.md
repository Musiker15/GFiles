# Stage 5g: tools for PDFs

Stage 5g added the menu **PDF** to the menu of PDFs, once **Settings → General → PDF tools** is on. The work is in `fg-pdf`,
the dialogs are in `fg-shell` (`file_actions/pdf/`), and Glint's crates changed in [patch 139](glint-patches.md).

| What | How |
|---|---|
| Combine | Each file in the order you choose, with its bookmarks and its form fields |
| Pages | Turn, move and delete them, save some as a file of their own, split the PDF |
| Make smaller | Without loss, or with pictures of at most 150 or 96 dots per inch as JPEG |
| Set or remove a password | AES-256 as in PDF 2.0 (revision 6) |

[lopdf](https://github.com/J-F-Liu/lopdf) 0.48 reads and writes the PDFs. The search in documents stays with the lopdf 0.42
that pdf-extract needs, so GFiles.exe has both, and is 2.3 MB (2.3 %) larger. Windows draws the pages.

## 1. What a file can't do

- PDFs are read and written in a process of its own (`GFiles.exe --pdf-worker`). It runs at low integrity, can't start other
  programs, is held to 4 GB of memory, and gets the files and passwords over its pipe. It can't change your files. GFiles
  itself writes what comes back.
- A PDF of more than 1 GB is refused.
- A deleted page is gone from the new file, with all that only it used.

## 2. Checked

- 41 tests of `fg-pdf`. Four of them start the process, and Windows opens what it made. The dialogs have window tests.
- Six manuals of 11 to 96 pages, combined, with their pages reversed and turned, made smaller, locked and unlocked. MuPDF
  found the same text, links, bookmarks and drawing on each page, and nothing to repair.
- A PDF with pictures of all kinds: 19.5 MB became 5.6 MB for the screen and 2.7 MB as small as possible.
- 24 PDFs that were broken on purpose were read or called damaged. None crashed or hung.
- MuPDF and Poppler open what GFiles locks, and GFiles opens what MuPDF locks.
- On the screen we went through each dialog, dragged and turned pages, and saw a locked PDF in the preview.

Not checked yet:

- Forms that somebody filled in with Acrobat.
- The dialogs in Arabic and with a screen reader.

## 3. On purpose

- The originals always stay, and `Ctrl+Z` takes the new files back.
- A new file has no digital signature, because a signature holds for one file only. GFiles says so first. What the stamp
  looks like on the page stays.
- A PDF that only its author may change needs the owner's password.
- A combined PDF has no password. Scripts and the tags for screen readers aren't taken over into it.
- A PDF with a password keeps it when its pages change or it gets smaller.
- If making a PDF smaller would save less than 1 %, there is no new file.

## 4. Known gaps

- Windows' own PDF reader knows no AES-256. GFiles shows such a PDF all the same, by unlocking it in memory. File Explorer's
  preview can't. Edge, Chrome, Firefox and Acrobat open it.
- Text recognition, changing text and signing aren't part of it.
