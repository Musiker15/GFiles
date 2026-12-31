//! The denser of the two ways in which books for Amazon's readers are packed (HUFF and CDIC): each code stands for a phrase
//! of the book's dictionary, and a phrase can be packed in the same way.

use super::super::Error;
use super::mobi::{long, short};

/// How deep phrases are made of phrases.
const DEEPEST: usize = 32;

/// How the codes of one length are told, and which phrases they stand for.
#[derive(Clone, Copy, Default)]
struct Length {
    least: u32,
    most: u32,
}

/// A phrase, and whether it is as it reads already.
struct Phrase {
    bytes: Vec<u8>,
    is_plain: bool,
}

/// What it takes to unpack a book.
pub(super) struct Huffman {
    /// By a code's first byte: how long it is at least, whether it is just that long, and the last code of that length.
    starts: Vec<(u32, bool, u32)>,
    lengths: [Length; 33],
    phrases: Vec<Phrase>,
}

impl Huffman {
    /// Reads the record `huff` with the codes, and those after it with the phrases.
    ///
    /// # Errors
    ///
    /// When they aren't such records.
    pub(super) fn read(huff: &[u8], dictionaries: &[Vec<u8>]) -> Result<Self, Error> {
        Self::of(huff, dictionaries).ok_or(Error::NoBook)
    }

    fn of(huff: &[u8], dictionaries: &[Vec<u8>]) -> Option<Self> {
        if !huff.starts_with(b"HUFF\0\0\0\x18") {
            return None;
        }
        let (starts_at, lengths_at) = (long(huff, 8)?, long(huff, 12)?);
        let starts = (0..256)
            .map(|nth| {
                let value = u32::try_from(long(huff, starts_at.checked_add(nth * 4)?)?).ok()?;
                let bits = value & 0x1F;
                let is_whole = value & 0x80 != 0;
                (bits != 0 && (bits > 8 || is_whole)).then(|| (bits, is_whole, last(value >> 8, bits)))
            })
            .collect::<Option<Vec<_>>>()?;
        let mut lengths = [Length::default(); 33];
        for (nth, length) in lengths.iter_mut().enumerate().skip(1) {
            let bits = u32::try_from(nth).ok()?;
            let at = lengths_at.checked_add((nth - 1) * 8)?;
            let least = u32::try_from(long(huff, at)?).ok()?;
            let most = u32::try_from(long(huff, at + 4)?).ok()?;
            *length = Length {
                least: least.checked_shl(32 - bits).unwrap_or(0),
                most: last(most, bits),
            };
        }
        let mut phrases = Vec::new();
        for dictionary in dictionaries {
            if !dictionary.starts_with(b"CDIC\0\0\0\x10") {
                return None;
            }
            let (all, bits) = (long(dictionary, 8)?, long(dictionary, 12)?);
            let here = 1_usize.checked_shl(u32::try_from(bits).ok()?)?;
            for nth in 0..here.min(all.saturating_sub(phrases.len())) {
                let at = 16 + short(dictionary, 16 + nth * 2)?;
                let length = short(dictionary, at)?;
                let bytes = dictionary.get(at + 2..at + 2 + (length & 0x7FFF))?.to_vec();
                phrases.push(Phrase {
                    bytes,
                    is_plain: length & 0x8000 != 0,
                });
            }
        }
        Some(Self {
            starts,
            lengths,
            phrases,
        })
    }

    /// Unpacks `packed` at the end of `into`, which gets no longer than `most`.
    ///
    /// # Errors
    ///
    /// When it is damaged.
    pub(super) fn unpack(&self, packed: &[u8], into: &mut Vec<u8>, most: usize) -> Result<(), Error> {
        self.unpack_at(packed, into, most, 0).ok_or(Error::NoBook)
    }

    fn unpack_at(&self, packed: &[u8], into: &mut Vec<u8>, most: usize, depth: usize) -> Option<()> {
        if depth > DEEPEST {
            return None;
        }
        let bits = packed.len() * 8;
        let mut at = 0;
        while at < bits && into.len() < most {
            let code = code_at(packed, at);
            let (mut length, is_whole, mut last) = *self.starts.get(usize::try_from(code >> 24).ok()?)?;
            if !is_whole {
                while code < self.lengths.get(usize::try_from(length).ok()?)?.least {
                    length += 1;
                }
                last = self.lengths.get(usize::try_from(length).ok()?)?.most;
            }
            at += usize::try_from(length).ok()?;
            if at > bits {
                break;
            }
            let nth = last.checked_sub(code)?.checked_shr(32 - length).unwrap_or(0);
            let phrase = self.phrases.get(usize::try_from(nth).ok()?)?;
            if phrase.is_plain {
                into.extend_from_slice(&phrase.bytes);
            } else {
                self.unpack_at(&phrase.bytes, into, most, depth + 1)?;
            }
        }
        Some(())
    }
}

/// The last number of 32 bits that begins with the `bits` of `code`.
fn last(code: u32, bits: u32) -> u32 {
    let after = (u64::from(code) + 1) << (32 - bits.min(32));
    u32::try_from(after.saturating_sub(1)).unwrap_or(u32::MAX)
}

/// The 32 bits from the bit `at` of `packed` on. What is after its end is 0.
fn code_at(packed: &[u8], at: usize) -> u32 {
    let mut eight = [0; 8];
    for (byte, from) in eight.iter_mut().zip(packed.iter().skip(at / 8)) {
        *byte = *from;
    }
    let bits = u64::from_be_bytes(eight) << (at % 8);
    u32::try_from(bits >> 32).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A book whose dictionary has three phrases: "ab" and "c" as they read, and one that is packed itself.
    ///
    /// Its codes are 1 (the first phrase), 01 (the second) and 00 (the third).
    fn records(third: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let mut huff = b"HUFF\0\0\0\x18".to_vec();
        huff.extend(24_u32.to_be_bytes());
        huff.extend((24_u32 + 1024).to_be_bytes());
        huff.extend([0; 8]);
        for first in 0..256_u32 {
            // Of one bit there is the code 1, the first phrase. Of two bits there are 01 and 00: the second and the third.
            let (bits, most) = if first >= 0x80 { (1, 1_u32) } else { (2, 2) };
            huff.extend(((most << 8) | 0x80 | bits).to_be_bytes());
        }
        huff.extend([0; 256]);
        let mut cdic = b"CDIC\0\0\0\x10".to_vec();
        cdic.extend(3_u32.to_be_bytes());
        cdic.extend(2_u32.to_be_bytes());
        let phrases: [(&[u8], bool); 3] = [(b"ab", true), (b"c", true), (third, false)];
        let mut rest = Vec::new();
        for (bytes, is_plain) in phrases {
            cdic.extend(u16::try_from(6 + rest.len()).unwrap().to_be_bytes());
            let length = u16::try_from(bytes.len()).unwrap() | if is_plain { 0x8000 } else { 0 };
            rest.extend(length.to_be_bytes());
            rest.extend(bytes);
        }
        cdic.extend(rest);
        (huff, cdic)
    }

    #[test]
    fn a_code_stands_for_a_phrase_and_a_phrase_can_be_packed_itself() {
        // 1, 01 and 1: "abcab". Filled up to a byte with ones, which are more of the first.
        let (huff, cdic) = records(&[0b1011_1111]);
        let book = Huffman::read(&huff, &[cdic]).unwrap();
        let unpacked = |packed: &[u8], most| {
            let mut into = Vec::new();
            book.unpack(packed, &mut into, most)
                .map(|()| String::from_utf8(into).unwrap())
        };
        assert_eq!(unpacked(&[0b1011_1111], 100).unwrap(), "abcababababab");
        let twice = format!("abcababababab{}", "ab".repeat(6));
        assert_eq!(unpacked(&[0b0011_1111], 100).unwrap(), twice, "the third phrase first");
        assert_eq!(unpacked(&[], 100).unwrap(), "");
        assert!(
            unpacked(&[0b1011_1111], 3).unwrap().len() <= 4,
            "no longer than is wanted"
        );
    }

    #[test]
    fn a_phrase_made_of_itself_and_records_that_are_none_are_refused() {
        let (huff, cdic) = records(&[0b0011_1111]);
        let book = Huffman::read(&huff, std::slice::from_ref(&cdic)).unwrap();
        assert!(book.unpack(&[0b0011_1111], &mut Vec::new(), 1 << 20).is_err());
        assert!(Huffman::read(&huff[..200], std::slice::from_ref(&cdic)).is_err());
        assert!(Huffman::read(b"none", &[]).is_err());
        assert!(Huffman::read(&huff, &[cdic[..20].to_vec()]).is_err());
        assert!(
            Huffman::read(&huff, &[])
                .unwrap()
                .unpack(&[1], &mut Vec::new(), 9)
                .is_err()
        );
    }

    /// Rare phrases have codes of more than eight bits, whose length only the second table says.
    #[test]
    fn long_codes_are_told_by_the_table_of_lengths() {
        let mut huff = b"HUFF\0\0\0\x18".to_vec();
        huff.extend(24_u32.to_be_bytes());
        huff.extend((24_u32 + 1024).to_be_bytes());
        huff.extend([0; 8]);
        for first in 0..256_u32 {
            // 1 is the first phrase. What begins with zeros has nine bits at least.
            let entry = if first >= 0x80 { (1 << 8) | 0x80 | 1 } else { 9 };
            huff.extend(u32::to_be_bytes(entry));
        }
        for bits in 1..=32_u32 {
            // The least code of nine bits is 1, which is the second phrase (2 - 1), and the least of ten is 1 too: the third
            // (3 - 1).
            let (least, most) = match bits {
                9 => (1, 2),
                10 => (1, 3),
                _ => (0, 0),
            };
            huff.extend(u32::to_be_bytes(least));
            huff.extend(u32::to_be_bytes(most));
        }
        let (_, mut cdic) = records(b"d");
        // The third one is as it reads.
        let at = cdic.len() - 3;
        cdic[at] |= 0x80;
        let book = Huffman::read(&huff, &[cdic]).unwrap();
        let mut into = Vec::new();
        // 1, 000000001, 0000000001 and 1, and ones to the end of the byte.
        book.unpack(&[0b1000_0000, 0b0100_0000, 0b0001_1111], &mut into, 5)
            .unwrap();
        assert_eq!(String::from_utf8(into).unwrap(), "abcdab");
    }
}
