//! Reads the workbook stream of an xls file exactly the way calamine does.
//!
//! The size prescan must look at the same bytes calamine will parse. Since
//! 0.39 calamine opens xls files with the `cfb` crate, so this does the same
//! with the same crate and the same stream choice. Any error makes the caller
//! reject the file.

use std::borrow::Cow;
use std::io::{Cursor, Read};

/// Any reason the stream cannot be read; the caller treats all as corrupt.
#[derive(Debug)]
pub struct OleError;

impl From<std::io::Error> for OleError {
    fn from(_: std::io::Error) -> Self {
        OleError
    }
}

/// The `Workbook` stream at the root, or `Book` if that cannot be opened, as
/// calamine selects it (`Xls::new_with_options`).
///
/// Expects bytes passed through [`repair_fat_padding`], like calamine gets them.
pub fn workbook_stream(bytes: &[u8]) -> Result<Vec<u8>, OleError> {
    let mut cfb = cfb::CompoundFile::open(Cursor::new(bytes))?;
    let mut stream = cfb
        .open_stream("Workbook")
        .or_else(|_| cfb.open_stream("Book"))?;
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf)?;
    Ok(buf)
}

const END_OF_CHAIN: u32 = 0xffff_fffe;
const FREE_SECTOR: u32 = 0xffff_ffff;
const MAX_REGULAR_SECTOR: u32 = 0xffff_fffa;
/// FAT sector ids listed in the header; more follow in DIFAT sectors.
const HEADER_DIFAT_ENTRIES: usize = 109;

/// Marks FAT entries beyond the end of the file as free where they say
/// "end of chain".
///
/// The last FAT sector covers more sectors than a small file has; the spec
/// (MS-CFB 2.3) pads it with free entries. SheetJS pads it with end-of-chain
/// entries instead, and `cfb` (and with it calamine) then rejects the file
/// ("FAT has 128 entries, but file has only 7 sectors"). No chain can use a
/// sector that does not exist, so freeing these entries changes nothing the
/// file says. Returns the bytes unchanged when nothing needs repair or the
/// header cannot be read; `cfb` reports those errors itself.
pub fn repair_fat_padding(bytes: &[u8]) -> Cow<'_, [u8]> {
    match fat_padding_offsets(bytes) {
        Some(offsets) if !offsets.is_empty() => {
            let mut fixed = bytes.to_vec();
            for at in offsets {
                fixed[at..at + 4].copy_from_slice(&FREE_SECTOR.to_le_bytes());
            }
            Cow::Owned(fixed)
        }
        _ => Cow::Borrowed(bytes),
    }
}

/// Byte offsets of end-of-chain FAT entries for sectors past the end of the file.
fn fat_padding_offsets(bytes: &[u8]) -> Option<Vec<usize>> {
    const SIGNATURE: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
    if bytes.get(..8)? != SIGNATURE {
        return None;
    }
    let sector_len: usize = match u16_at(bytes, 30)? {
        9 => 512,
        12 => 4096,
        _ => return None,
    };
    // Same count as `cfb`: every sector after the header, a partial last one included.
    let num_sectors = bytes.len().div_ceil(sector_len).checked_sub(1)?;
    let sector = |id: u32| -> Option<usize> {
        if id > MAX_REGULAR_SECTOR {
            return None;
        }
        let start = (id as usize).checked_add(1)?.checked_mul(sector_len)?;
        (start.checked_add(sector_len)? <= bytes.len()).then_some(start)
    };

    // Only the last FAT sector can hold padding. A FAT with more sectors than
    // the file needs is left to `cfb`, which bounds the work on hostile input.
    let per_sector = sector_len / 4;
    let num_fat_sectors = u32_at(bytes, 44)? as usize;
    if num_fat_sectors == 0 || num_fat_sectors != num_sectors.div_ceil(per_sector) {
        return None;
    }
    let last = num_fat_sectors - 1;
    let last_id = if last < HEADER_DIFAT_ENTRIES {
        u32_at(bytes, 76 + 4 * last)?
    } else {
        // Walk the DIFAT chain to the sector that lists the last FAT sector;
        // the hop count is fixed by `last`, so a cycle cannot loop.
        let per_difat = per_sector - 1;
        let (hops, index) = (
            (last - HEADER_DIFAT_ENTRIES) / per_difat,
            (last - HEADER_DIFAT_ENTRIES) % per_difat,
        );
        let mut difat = u32_at(bytes, 68)?;
        for _ in 0..hops {
            difat = u32_at(bytes, sector(difat)? + 4 * per_difat)?;
        }
        u32_at(bytes, sector(difat)? + 4 * index)?
    };

    let start = sector(last_id)?;
    let first_entry = last * per_sector;
    let mut offsets = Vec::new();
    for i in num_sectors.saturating_sub(first_entry)..per_sector {
        let at = start + 4 * i;
        if u32_at(bytes, at)? == END_OF_CHAIN {
            offsets.push(at);
        }
    }
    Some(offsets)
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_ole_bytes_are_left_alone() {
        assert!(matches!(repair_fat_padding(b""), Cow::Borrowed(_)));
        assert!(matches!(
            repair_fat_padding(&[0xd0, 0xcf]),
            Cow::Borrowed(_)
        ));
        assert!(matches!(repair_fat_padding(&[0u8; 600]), Cow::Borrowed(_)));
    }
}
