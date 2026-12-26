# Stage 5b: converting files

Stage 5b added **Convert…** to the menu of pictures, songs, videos and documents. The conversions are in `fg-convert`,
and the dialog is in `fg-shell` (`file_actions/convert.rs`). Glint's crates changed in
[patches 119 to 121](glint-patches.md).

| What | By |
|---|---|
| JPEG, PNG, TIFF, BMP, GIF, ICO, SVG, pictures to PDF | GFiles |
| HEIC and cameras' RAW files, and TIFF files with several pages | The codecs of Windows |
| WebP and AVIF, sound, videos | FFmpeg |
| Documents of text | pandoc |
| PDFs of documents | Word, Excel or PowerPoint, else LibreOffice, else Edge |

FFmpeg and pandoc install from the dialog when a conversion needs them.

## 1. What a file can't do

A file to convert may come from anywhere, so each program gets as little as it needs:

- FFmpeg reads only kinds of files that hold their pictures and sound themselves. A playlist under the name of a video
  is refused, because it could have FFmpeg open any other file.
- pandoc takes in pictures in the document or in its folder. Addresses that lead out of that folder, to a drive, to
  another PC or to the web are left out, and so is every setting by which a document names a file.
- Edge prints a page from a small server on this PC that gives out the page and the pictures, styles and fonts beside
  it. Scripts and frames don't run, and nothing else can be reached. After three minutes it is ended.
- Office runs without macros. It is closed only if it was started for this and nobody has opened anything in it since.
  **Office and LibreOffice open a document as they always do, so pictures it links to are fetched.**
- A drawing or a photo that wouldn't fit in memory is refused.

## 2. Checked

Each conversion has a test that opens what was made. Those that need FFmpeg, pandoc, Office or Edge are `#[ignore]`d and
run with `cargo test -p fg-convert --lib -- --include-ignored`. All 32 passed on December 25, 2026 with FFmpeg 9.0.2,
pandoc 3.15, Office and Edge. The limits in section 1 have tests with files that try to get around them, except those
of Office.

The tests that need FFmpeg passed again on December 26, 2026 with FFmpeg 9.1.

On the screen we went through the dialog, converted four photos, watched the progress and took it back with `Ctrl+Z`.

Not checked yet:

- RAW files from a real camera.
- LibreOffice, which isn't on the PC the tests ran on.
- The dialog in Arabic and with a screen reader.

## 3. On purpose

- The originals always stay.
- **Keep date, place and camera** is offered for JPEG, PNG and WebP. AVIF, TIFF, BMP, GIF, icons and PDFs don't keep
  them.
- A video becomes a GIF 480 pixels high unless you choose another size.
- A photo that moves stays one as GIF and WebP. The other kinds get its first picture.

## 4. Known gaps

- Undoing takes back the files. A folder that was made for them stays, empty.
- Stopping while Office works leaves Office to finish that document in the background. What it makes is thrown away.
