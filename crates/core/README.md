# excel-rs-core

Read spreadsheets (xlsx, xls, xlsb, ods, csv) and write xlsx in Rust. This is the core of the npm package [`@10eputzen/excel-rs`](https://www.npmjs.com/package/@10eputzen/excel-rs). It is not related to the crate `excel-rs`.

Reading is built on [calamine](https://crates.io/crates/calamine). The crate adds checks against files that make calamine reserve gigabytes from a few kilobytes: a far-away cell in xls, repeated rows and columns in ods, millions of shared strings in xlsx and xlsb, xlsb records that claim more bytes than they have. An allocation that fails aborts the process, so these files are rejected before calamine parses them.

## Read one sheet

```rust
use excel_rs_core::{read_sheet, ReadOptions, Value};

let bytes = std::fs::read("data.xlsx")?;
let data = read_sheet(&bytes, &ReadOptions::default())?;
for row in data.rows {
    // Value::Number, String, Bool, Date (Unix milliseconds) or Empty
}
```

The default limits (50 MB input, 200 MB uncompressed, 2,000,000 cells) suit a server. Raise them in `ReadOptions` for larger files.

## Use only the checks

Programs that read formats, formulas or several sheets with calamine themselves run the checks on the bytes first and open the same bytes afterwards:

```rust
use std::io::Cursor;
use excel_rs_core::{align_zip_headers, check, detect, Limits};

let bytes = std::fs::read("data.xlsx")?;
check(&bytes, detect(&bytes)?, &Limits::default())?;
let bytes = align_zip_headers(&bytes)?.into_owned();
let workbook = calamine::open_workbook_auto_from_rs(Cursor::new(bytes))?;
```

`align_zip_headers` is optional. Some programs write zip headers that contradict each other in the modification time or the data descriptor flag; calamine rejects these files, although their content is unambiguous. The function settles these two fields and nothing else.

The checks follow calamine's reader of the version this crate depends on, so use the same calamine version. They cover what calamine loads when a workbook is opened. A sheet of an xlsx or xlsb file can still claim a far-away cell: read it with `worksheet_cells_reader` and bound the extent yourself.

The single checks (`check::check_xls`, `check_ods`, `check_xlsx_strings`, `check_xlsb`, `check_zip_size`) are public too.

## csv

`decode_text` recognises UTF-8 with and without a byte order mark, UTF-16 (also without a byte order mark) and Windows-1252, and says which it found. `detect_delimiter` finds `;`, `,`, tab or `|` and returns `None` for a file with one column.

## Features

- `write` (default): `write_xlsx_json` writes xlsx files with [rust_xlsxwriter](https://crates.io/crates/rust_xlsxwriter). Turn it off with `default-features = false` if you only read.

## License

MIT or Apache-2.0, at your option.
