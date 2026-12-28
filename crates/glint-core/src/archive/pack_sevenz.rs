//! Files into a 7z, packed on every core. Each file is a block of its own, so that one is read without the others, and
//! taken out or renamed later without packing the rest again. A small file is packed whole by one thread, and a big one
//! in chunks by the LZMA2 encoder's own threads.

use super::Skipped;
use super::compress::{Error, Source, with_dates};
use super::pack::{Item, Tally, left_out};
use super::packing::{Pace, Step, each_item, fitting};
use super::parallel::cores;
use glint_model::archives::PackLevel;
use sevenz_rust2::encoder_options::{AesEncoderOptions, Lzma2Options};
use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderConfiguration, PreparedBlock, SourceReader, prepare_block};
use std::fs::File;
use std::io::{Cursor, Seek, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

/// How LZMA2 packs at a level.
pub(super) struct Lzma {
    preset: u32,
    /// How far back it looks for what repeats, which is what the preset says.
    dictionary: u32,
    /// How much of a big file one thread packs at a time, and the biggest file that is packed whole.
    chunk: u64,
}

impl Lzma {
    pub(super) fn of(level: PackLevel) -> Lzma {
        match level {
            PackLevel::Fast => Lzma {
                preset: 1,
                dictionary: 1 << 20,
                chunk: 4 << 20,
            },
            PackLevel::Normal => Lzma {
                preset: 6,
                dictionary: 8 << 20,
                chunk: 16 << 20,
            },
            PackLevel::Small => Lzma {
                preset: 9,
                dictionary: 64 << 20,
                chunk: 64 << 20,
            },
        }
    }

    /// How many of `threads` threads can pack at once in half of `free` bytes of memory: each keeps twelve times the
    /// dictionary, and two chunks unpacked and packed.
    pub(super) fn threads(&self, threads: usize, free: u64) -> usize {
        fitting(threads, u64::from(self.dictionary) * 12 + self.chunk * 4, free)
    }
}

/// How often the password of a 7z is hashed to make its key, as a power of two: half a million times, as 7-Zip does it.
/// That is what each guess at the password costs. An earlier sevenz-rust2 hashed it 256 times where it wasn't told.
const KEY_CYCLES: u8 = 19;

/// How the entries of a 7z are encrypted: AES-256 behind `password`, when there is one. What is made here is cloned for
/// each entry, as the clones share the key, which takes long to make on purpose.
pub(super) fn encryption(password: Option<&str>) -> Option<EncoderConfiguration> {
    password.map(|password| {
        let mut options = AesEncoderOptions::new(password.into());
        options.num_cycles_power = KEY_CYCLES;
        options.into()
    })
}

/// The methods an entry is packed with: `lzma`, behind `encryption` when there is one.
pub(super) fn methods(encryption: Option<&EncoderConfiguration>, lzma: Lzma2Options) -> Vec<EncoderConfiguration> {
    encryption.cloned().into_iter().chain([lzma.into()]).collect()
}

/// The methods for a block of `bytes` that several files are packed into together, on as many cores as there is memory
/// for, until `cancelled` is set.
pub(super) fn solid(
    encryption: Option<&EncoderConfiguration>,
    bytes: u64,
    cancelled: Arc<AtomicBool>,
) -> Vec<EncoderConfiguration> {
    let lzma = Lzma::of(PackLevel::Normal);
    let chunks = usize::try_from(bytes / lzma.chunk + 1).unwrap_or(usize::MAX);
    let free = glint_win::system_information::available_memory().unwrap_or(0);
    let threads = lzma.threads(cores().min(chunks), free);
    let mut options = Lzma2Options::from_level_mt(lzma.preset, u32::try_from(threads).unwrap_or(1), lzma.chunk);
    options.set_cancellation(cancelled);
    methods(encryption, options)
}

/// Writes `items` into `archive` with LZMA2, each with its dates, behind `encryption` when there is one. A file that
/// can't be opened goes to `skipped`. Returns how many files were written.
///
/// # Errors
///
/// When the 7z can't be written, a file can't be read to its end, or the tab cancels.
pub(super) fn seven_z_items<W: Write + Seek>(
    archive: &mut ArchiveWriter<W>,
    items: &[Item],
    encryption: Option<&EncoderConfiguration>,
    pace: &Pace,
    tally: &Tally,
    skipped: &mut Vec<Skipped>,
) -> Result<usize, Error> {
    // A file packed whole takes many seconds too, so each one's encoder is told of a cancel.
    passing_on(tally.cancel(), |cancelled| {
        seven_z_files(archive, items, encryption, pace, tally, skipped, &cancelled)
    })
}

/// [`seven_z_items`], with the flag that stops the encoders.
///
/// # Errors
///
/// As [`seven_z_items`].
fn seven_z_files<W: Write + Seek>(
    archive: &mut ArchiveWriter<W>,
    items: &[Item],
    encryption: Option<&EncoderConfiguration>,
    pace: &Pace,
    tally: &Tally,
    skipped: &mut Vec<Skipped>,
    cancelled: &Arc<AtomicBool>,
) -> Result<usize, Error> {
    let lzma = Lzma::of(pace.level);
    // Not known, it is taken for little.
    let free = glint_win::system_information::available_memory().unwrap_or(0);
    // While a big file is packed on threads of its own, those that pack the small ones go on.
    let sets = if items.iter().any(|item| item.size > lzma.chunk) {
        2
    } else {
        1
    };
    let pace = Pace {
        threads: lzma.threads(pace.threads, free / sets),
        ..*pace
    };
    let mut written = 0usize;
    each_item(
        items,
        &pace,
        lzma.chunk,
        tally,
        |item, meta, bytes| {
            let mut entry = with_dates(ArchiveEntry::new_file(&item.name), meta);
            if bytes.is_empty() {
                // An empty file has no stream, as 7-Zip writes it.
                entry.has_stream = false;
                return Ok((Some(entry), None));
            }
            let mut options = Lzma2Options::from_level(lzma.preset);
            // What reaches past the file's start only takes memory.
            let reach = u32::try_from(bytes.len().next_power_of_two()).unwrap_or(u32::MAX);
            options.set_dictionary_size(reach.clamp(64 << 10, lzma.dictionary));
            options.set_cancellation(cancelled.clone());
            let block = prepare_block(
                Arc::new(methods(encryption, options)),
                vec![entry],
                vec![SourceReader::new(Cursor::new(bytes))],
            )?;
            Ok((None, Some(block)))
        },
        |item, step: Step<(Option<ArchiveEntry>, Option<PreparedBlock>)>| {
            match step {
                Step::Folder(meta) => {
                    let folder = ArchiveEntry::new_directory(item.name.trim_end_matches('/'));
                    archive.push_archive_entry::<File>(with_dates(folder, &meta), None)?;
                    return Ok(());
                }
                Step::Left(left) => {
                    skipped.push(left);
                    return Ok(());
                }
                Step::Packed((empty, block)) => {
                    if let Some(empty) = empty {
                        archive.push_archive_entry::<File>(empty, None)?;
                    }
                    if let Some(block) = block {
                        archive.push_prepared_block(block)?;
                    }
                }
                Step::Big => {
                    let file = match File::open(&item.path) {
                        Ok(file) => file,
                        Err(e) => {
                            skipped.push(left_out(&item.path, &e));
                            return Ok(());
                        }
                    };
                    let mut options =
                        Lzma2Options::from_level_mt(lzma.preset, u32::try_from(pace.threads).unwrap_or(1), lzma.chunk);
                    options.set_cancellation(cancelled.clone());
                    big(archive, item, file, methods(encryption, options), tally)?;
                    // For what comes after: without the threads, and without a cancel nobody passes on any more.
                    archive.set_content_methods(methods(encryption, Lzma2Options::from_level(lzma.preset)));
                }
            }
            written += 1;
            Ok(())
        },
    )?;
    Ok(written)
}

/// Writes `file`, opened from `item`'s path, into `archive` as `item`, with the dates of the file that is open, packed
/// with `methods`.
///
/// # Errors
///
/// When the file's metadata can't be read, the 7z can't be written, the file can't be read to its end, or the tab
/// cancels.
fn big<W: Write + Seek>(
    archive: &mut ArchiveWriter<W>,
    item: &Item,
    file: File,
    methods: Vec<EncoderConfiguration>,
    tally: &Tally,
) -> Result<(), Error> {
    // The open file's, as a folder may have taken its path since, and a folder's entry leaves the file's bytes out.
    let meta = file.metadata().map_err(|error| Error::Read {
        path: item.path.clone(),
        error,
    })?;
    let entry = with_dates(ArchiveEntry::new_file(&item.name), &meta);
    let mut source = Source::new(file, &item.path, tally);
    archive.set_content_methods(methods);
    let pushed = archive.push_archive_entry(entry, Some(&mut source)).map(|_| ());
    pushed.map_err(|e| source.failure(e))
}

/// Runs `work` with a flag that is set once `cancel` is. The encoders take a flag of their own, and pack for many
/// seconds before the next byte is read, where a cancel would be seen.
pub(super) fn passing_on<T>(cancel: &AtomicBool, work: impl FnOnce(Arc<AtomicBool>) -> T) -> T {
    let passed = Arc::new(AtomicBool::new(false));
    passing_to(cancel, &passed, || work(passed.clone()))
}

/// Runs `work`, and sets `passed` once `cancel` is set meanwhile.
pub(super) fn passing_to<T>(cancel: &AtomicBool, passed: &AtomicBool, work: impl FnOnce() -> T) -> T {
    let (done, until_done) = channel::<()>();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            while until_done.recv_timeout(Duration::from_millis(50)) == Err(RecvTimeoutError::Timeout) {
                if cancel.load(Ordering::Relaxed) {
                    passed.store(true, Ordering::Relaxed);
                    return;
                }
            }
        });
        // Dropped with a panic of the work too, so the thread ends.
        let _done = done;
        work()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract::testing::Scratch;
    use crate::archive::pack::items_of;
    use sevenz_rust2::NtTime;
    use std::fs;
    use std::time::SystemTime;

    #[test]
    fn little_memory_means_fewer_threads() {
        let gb = 1 << 30;
        let normal = Lzma::of(PackLevel::Normal);
        assert_eq!(normal.threads(16, 0), 1);
        assert_eq!(normal.threads(16, gb), 3);
        assert_eq!(normal.threads(16, 64 * gb), 16);
        let small = Lzma::of(PackLevel::Small);
        assert_eq!(small.threads(16, 4 * gb), 2);
        assert_eq!(Lzma::of(PackLevel::Fast).threads(16, 4 * gb), 16);
    }

    #[test]
    fn a_cancel_is_passed_on_while_the_work_runs() {
        let cancel = AtomicBool::new(false);
        let seen = passing_on(&cancel, |passed| {
            cancel.store(true, Ordering::Relaxed);
            let start = std::time::Instant::now();
            while !passed.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(5));
            }
            passed.load(Ordering::Relaxed)
        });
        assert!(seen);
    }

    /// Bug: a file whose path a folder took once the file was open went into a 7z as that folder, without the file's
    /// bytes or dates.
    #[test]
    fn a_file_whose_path_a_folder_takes_once_it_is_open_goes_into_a_7z_whole() {
        let dir = Scratch::new("taken7z");
        let path = dir.join("a.txt");
        fs::write(&path, b"bytes").unwrap();
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let (items, _) = items_of(std::slice::from_ref(&path));
        let file = File::open(&path).unwrap();
        // Another program moves the open file away and makes a folder of its name.
        fs::rename(&path, dir.join("moved.txt")).unwrap();
        fs::create_dir(&path).unwrap();
        let cancel = AtomicBool::new(false);
        let tally = Tally::new(5, &cancel, &|_, _| {});
        let mut archive = ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
        big(
            &mut archive,
            &items[0],
            file,
            methods(None, Lzma2Options::from_level_mt(6, 2, 16 << 20)),
            &tally,
        )
        .unwrap();
        let made = archive.finish().unwrap().into_inner();
        let mut reader = sevenz_rust2::ArchiveReader::new(Cursor::new(made), sevenz_rust2::Password::empty()).unwrap();
        let entry = reader.archive().files[0].clone();
        assert_eq!((entry.name(), entry.is_directory()), ("a.txt", false));
        assert_eq!(entry.last_modified_date(), NtTime::try_from(modified).unwrap());
        assert_eq!(reader.read_file("a.txt").unwrap(), b"bytes");
    }
}
