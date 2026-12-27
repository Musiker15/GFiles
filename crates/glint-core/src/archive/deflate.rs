//! Deflate on every core. A stream is cut into blocks of 1 MB, each packed on its own and ended on a whole byte, so
//! that one after another they are one stream any program reads. It gets a fraction of a percent bigger than packed in
//! one go, as a block doesn't refer back into the one before.

use super::parallel::in_order;
use flate2::Compression;
use flate2::write::DeflateEncoder;
use glint_model::archives::PackLevel;
use std::io::{self, Write};
use std::sync::mpsc::Receiver;

/// How much of a stream one thread packs at a time.
pub(super) const BLOCK: usize = 1 << 20;

/// What ends a stream after its blocks: a last block with nothing in it.
const END: [u8; 2] = [0x03, 0x00];

/// zlib's level for `level`.
pub(super) fn zlib_level(level: PackLevel) -> u32 {
    match level {
        PackLevel::Fast => 1,
        PackLevel::Normal => 6,
        PackLevel::Small => 9,
    }
}

/// A block of a stream, packed.
pub(super) struct Block {
    pub(super) packed: Vec<u8>,
    /// The CRC32 of what is packed, with its length, to be combined with the other blocks'.
    pub(super) crc: crc32fast::Hasher,
    /// The bytes that are packed.
    pub(super) size: u64,
}

/// Packs `bytes` as a block that others can follow.
///
/// # Errors
///
/// When the compressor fails.
pub(super) fn block(bytes: &[u8], level: PackLevel) -> io::Result<Block> {
    let mut encoder = DeflateEncoder::new(Vec::with_capacity(bytes.len() / 2), Compression::new(zlib_level(level)));
    encoder.write_all(bytes)?;
    // Ends the block on a whole byte, and doesn't end the stream.
    encoder.flush()?;
    let mut crc = crc32fast::Hasher::new();
    crc.update(bytes);
    Ok(Block {
        packed: std::mem::take(encoder.get_mut()),
        crc,
        size: bytes.len() as u64,
    })
}

/// Compresses what comes through `pieces` into `out` as gzip, on `threads` threads, until the channel closes, and gives
/// `out` back.
///
/// # Errors
///
/// When `out` can't be written. The channel then closes early.
pub(super) fn gzip_into<W: Write>(
    pieces: Receiver<Vec<u8>>,
    mut out: W,
    level: PackLevel,
    threads: usize,
) -> io::Result<W> {
    // Deflate, no name and no date, as what is inside has its own, how hard it is packed, and made on no system in
    // particular.
    let hard = match level {
        PackLevel::Fast => 4,
        PackLevel::Normal => 0,
        PackLevel::Small => 2,
    };
    out.write_all(&[0x1F, 0x8B, 8, 0, 0, 0, 0, 0, hard, 255])?;
    let mut crc = crc32fast::Hasher::new();
    let mut size = 0u64;
    in_order(
        threads,
        move || pieces.recv().ok(),
        |piece| block(&piece, level),
        |packed: io::Result<Block>| {
            let packed = packed?;
            out.write_all(&packed.packed)?;
            crc.combine(&packed.crc);
            size += packed.size;
            Ok::<_, io::Error>(())
        },
    )?;
    out.write_all(&END)?;
    out.write_all(&crc.finalize().to_le_bytes())?;
    #[expect(clippy::cast_possible_truncation, reason = "gzip keeps the length modulo 2^32")]
    out.write_all(&(size as u32).to_le_bytes())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use std::io::Read;
    use std::sync::mpsc::sync_channel;

    /// Text that packs well, a different line each time.
    fn text(len: usize) -> Vec<u8> {
        let mut text: Vec<u8> = (0u32..)
            .flat_map(|n| format!("line {n} of the file\n").into_bytes())
            .take(len)
            .collect();
        text.truncate(len);
        text
    }

    fn gzip(pieces: &[&[u8]], level: PackLevel, threads: usize) -> Vec<u8> {
        let (sender, receiver) = sync_channel(pieces.len().max(1));
        for piece in pieces {
            sender.send(piece.to_vec()).unwrap();
        }
        drop(sender);
        gzip_into(receiver, Vec::new(), level, threads).unwrap()
    }

    #[test]
    fn a_gzip_packed_in_blocks_is_one_stream_that_reads_back() {
        let text = text(3 * BLOCK + 17);
        for level in [PackLevel::Fast, PackLevel::Normal, PackLevel::Small] {
            for threads in [1, 4] {
                let packed = gzip(&text.chunks(BLOCK).collect::<Vec<_>>(), level, threads);
                assert!(packed.len() < text.len() / 2);
                let mut decoder = GzDecoder::new(packed.as_slice());
                let mut back = Vec::new();
                decoder.read_to_end(&mut back).unwrap();
                assert!(back == text, "{level:?} on {threads} threads");
                // Read to its very end: one member, and nothing after it.
                assert_eq!(decoder.into_inner(), &[] as &[u8]);
            }
        }
    }

    #[test]
    fn a_gzip_of_nothing_reads_back() {
        let mut back = Vec::new();
        GzDecoder::new(gzip(&[], PackLevel::Normal, 2).as_slice())
            .read_to_end(&mut back)
            .unwrap();
        assert_eq!(back, [0u8; 0]);
    }

    #[test]
    fn a_disk_that_is_full_ends_the_gzip() {
        struct Full(usize);
        impl Write for Full {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.0 = self
                    .0
                    .checked_sub(buf.len())
                    .ok_or_else(|| io::Error::from(io::ErrorKind::StorageFull))?;
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let (sender, receiver) = sync_channel(1);
        std::thread::scope(|scope| {
            let sent = scope.spawn(move || {
                let mut sent = 0;
                while sent < 1000 && sender.send(vec![7; BLOCK]).is_ok() {
                    sent += 1;
                }
                sent
            });
            let failed = gzip_into(receiver, Full(3000), PackLevel::Normal, 2).err().unwrap();
            assert_eq!(failed.kind(), io::ErrorKind::StorageFull);
            assert!(sent.join().unwrap() < 1000, "the tar is no longer taken");
        });
    }
}
