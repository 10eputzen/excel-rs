//! Read and write spreadsheets: xlsx, xls, xlsb, ods and csv in, xlsx out.
//!
//! This crate is the pure-Rust core of the `@10eputzen/excel-rs` npm package.
//! It can be used on its own in three ways:
//!
//! - [`read_sheet`] reads one sheet into rows of [`Value`]s, with limits
//!   against oversized and malicious files.
//! - [`check()`] runs only the safety checks, for programs that open files
//!   with [calamine](https://docs.rs/calamine) themselves (formats, formulas,
//!   several sheets). Call it on the bytes before `open_workbook*`.
//! - [`decode_text`] and [`detect_delimiter`] recognise the encoding and the
//!   delimiter of csv files as spreadsheet programs write them.
//!
//! ```
//! use excel_rs_core::{check, detect, Limits};
//!
//! let bytes = b"Name;Wert\nA;1\n";
//! let format = detect(bytes)?;
//! check(bytes, format, &Limits::default())?;
//! # Ok::<(), excel_rs_core::Error>(())
//! ```
//!
//! The checks mirror calamine's reader of the version this crate depends on.
//! Use the same calamine version (cargo shares it when the requirements match).
//!
//! Writing xlsx ([`write_xlsx_json`]) needs the default feature `write`.

pub mod check;
mod csv_read;
mod detect;
mod error;
mod ole;
mod prescan;
mod read;
mod value;
#[cfg(feature = "write")]
mod write;
mod zip_headers;

pub use check::{check, Limits};
pub use csv_read::{decode_text, detect_delimiter, CsvEncoding, CsvOptions, TextEncoding};
pub use detect::{detect, Format};
pub use error::{Error, ErrorCode, Result};
pub use read::{read_sheet, ReadOptions, SheetData, SheetSelector};
pub use value::Value;
#[cfg(feature = "write")]
pub use write::write_xlsx_json;
pub use zip_headers::align_zip_headers;
