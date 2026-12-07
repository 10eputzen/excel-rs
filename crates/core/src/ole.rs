//! Reads the workbook stream of an xls file exactly the way calamine does.
//!
//! The size prescan must look at the same bytes calamine will parse. Since
//! 0.39 calamine opens xls files with the `cfb` crate, so this does the same
//! with the same crate and the same stream choice. Any error makes the caller
//! reject the file.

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
pub fn workbook_stream(bytes: &[u8]) -> Result<Vec<u8>, OleError> {
    let mut cfb = cfb::CompoundFile::open(Cursor::new(bytes))?;
    let mut stream = cfb
        .open_stream("Workbook")
        .or_else(|_| cfb.open_stream("Book"))?;
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf)?;
    Ok(buf)
}
