//! Checks that run on the raw bytes before a parser sees them.
//!
//! calamine allocates memory from what a file claims: a cell far away (xls),
//! repeated rows and columns (ods), the number of shared strings (xlsx, xlsb)
//! or the length of a record (xlsb). A file of a few kilobytes can make it
//! reserve gigabytes, and an allocation failure aborts the process instead of
//! returning an error. [`check`] rejects such files first. Programs that open
//! files with calamine themselves call it before `open_workbook*`.
//!
//! The individual checks are public too, for callers that already know which
//! part of a file they are about to read.

use crate::detect::Format;
use crate::error::{Error, Result};

pub use crate::detect::check_zip_size;
pub use crate::prescan::{check_ods, check_xls, check_xlsb, check_xlsx_strings};

/// Upper bounds for a file and what calamine builds from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Size of the file in bytes.
    pub max_bytes: usize,
    /// Total uncompressed size of the entries of a zip-based file (xlsx, xlsb, ods).
    pub max_uncompressed_bytes: u64,
    /// Rows of one sheet.
    pub max_rows: usize,
    /// Cells (rows × columns) of all sheets that calamine loads as a dense grid
    /// when the file is opened (xls, ods), and shared strings (xlsx, xlsb).
    pub max_cells: usize,
}

impl Default for Limits {
    /// The defaults of [`ReadOptions`](crate::ReadOptions): sized for servers.
    /// A desktop program may raise them.
    fn default() -> Self {
        Limits {
            max_bytes: 50 * 1024 * 1024,
            max_uncompressed_bytes: 200 * 1024 * 1024,
            max_rows: 1_048_576,
            max_cells: 2_000_000,
        }
    }
}

/// Runs every check for a file of the given format. `Ok` means calamine can
/// open the file and read its sheets without allocating more than the limits
/// allow; it does not mean the file is valid.
///
/// For xlsx and xlsb the check covers what calamine loads when the workbook is
/// opened (shared strings, record lengths). A sheet itself can still claim a
/// far-away cell: read it cell by cell (`worksheet_cells_reader`) and bound
/// the extent, or check the dimensions before calling `worksheet_range`.
///
/// Errors: [`ErrorCode::TooLarge`](crate::ErrorCode::TooLarge) for a file
/// beyond the limits, [`ErrorCode::CorruptFile`](crate::ErrorCode::CorruptFile)
/// for one the checks cannot read (they fail closed).
pub fn check(bytes: &[u8], format: Format, limits: &Limits) -> Result<()> {
    if bytes.len() > limits.max_bytes {
        return Err(Error::too_large(format!(
            "input exceeds {} bytes",
            limits.max_bytes
        )));
    }
    if matches!(format, Format::Xlsx | Format::Xlsb | Format::Ods) {
        // Must start like a zip archive. calamine would otherwise parse an OLE
        // container (e.g. a password-protected xlsx) with its own reader, which
        // follows cyclic sector chains until memory runs out (found by fuzzing).
        if !bytes.starts_with(b"PK\x03\x04") {
            return Err(Error::corrupt(
                "not a zip archive (password-protected files are not supported)",
            ));
        }
        check_zip_size(bytes, limits.max_uncompressed_bytes)?;
    }
    match format {
        Format::Csv => Ok(()),
        Format::Xlsx => check_xlsx_strings(bytes, limits.max_cells),
        Format::Xlsb => check_xlsb(bytes, limits.max_cells),
        Format::Xls => check_xls(bytes, limits.max_rows, limits.max_cells),
        Format::Ods => check_ods(bytes, limits.max_rows, limits.max_cells),
    }
}
