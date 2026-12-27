use std::borrow::Cow;
use std::io::Cursor;

use crate::detect::ZIP_MAGIC;
use crate::error::{Error, Result};

/// Flag bit 3: sizes and checksum follow the data instead of being in the local header.
const DATA_DESCRIPTOR: u8 = 1 << 3;

/// Settles harmless contradictions in a zip archive (xlsx, xlsb, ods), so that
/// calamine opens it. Returns the bytes unchanged, without a copy, if there are
/// none or the file is not a zip archive (xls, csv).
///
/// A zip archive describes each entry twice: in a local header in front of the
/// data and in the central directory at the end. calamine rejects an entry if
/// the two differ, because another program could then see different data. That
/// also hits files whose writer read the clock once per header, or set the data
/// descriptor flag in the local header only. Both leave the content unambiguous.
///
/// Only the modification time and the data descriptor flag are copied, from the
/// local header to the central directory. Names, sizes, checksums, compression
/// and encryption stay as they are, so calamine still rejects a file that
/// contradicts itself there.
///
/// [`read_sheet`](crate::read_sheet) does this itself. Programs that open files
/// with calamine call it after [`check`](crate::check()) and open the result.
pub fn align_zip_headers(bytes: &[u8]) -> Result<Cow<'_, [u8]>> {
    if !bytes.starts_with(ZIP_MAGIC) {
        return Ok(Cow::Borrowed(bytes));
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(Error::corrupt)?;
    let mut out = Cow::Borrowed(bytes);
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i).map_err(Error::corrupt)?;
        // Offsets of the fields: local flags 6, time and date 10–13; central 8 and 12–15.
        let local = field_range(entry.header_start(), 6, 8);
        let central = field_range(entry.central_header_start(), 8, 8);
        let (Some(local), Some(central)) = (local, central) else {
            continue;
        };
        let (Some(from), Some(to)) = (bytes.get(local), bytes.get(central.clone())) else {
            continue;
        };
        let mut aligned = [0u8; 8];
        aligned.copy_from_slice(to);
        aligned[0] = (to[0] & !DATA_DESCRIPTOR) | (from[0] & DATA_DESCRIPTOR);
        aligned[4..].copy_from_slice(&from[4..]);
        if aligned != to {
            out.to_mut()[central].copy_from_slice(&aligned);
        }
    }
    Ok(out)
}

fn field_range(header: u64, offset: usize, len: usize) -> Option<std::ops::Range<usize>> {
    let start = usize::try_from(header).ok()?.checked_add(offset)?;
    Some(start..start.checked_add(len)?)
}
