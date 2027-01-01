# Changelog

## Unreleased

- Reading uses calamine 0.41: more broken xls and xlsb files give an error instead of a panic, and number formats of old xls files (Excel 5/95) are read correctly.
- xlsb: the check for records that claim a huge size also covers sheets whose relationships carry a namespace prefix, which calamine now accepts.

## 0.6.1 – 2026-12-27

- xlsx, xlsb and ods files whose zip headers disagree about the modification time, or about where the sizes are stored, are read again. Before (since 0.5.1), they failed with `CORRUPT_FILE` ("header inconsistency detected"). Libraries such as write-excel-file produce them, some only now and then, when the clock ticks between two headers. Contradicting names, sizes and checksums are still rejected.
- Rust: `align_zip_headers` does the same for programs that open files with calamine themselves.

## 0.6.0 – 2026-12-23

- Writing: a custom number format longer than 255 characters (Excel's limit) fails with `INVALID_INPUT`. Before, the file was written, and reading it back with overflow checks on panicked. Found by fuzzing.
- **Changed (ods):** a time (`08:30`) is returned as text `HH:MM` or `HH:MM:SS`, as in the other formats, and one of 24 hours or more as a number of days. Before, it was the raw text `PT08H30M00S`.
- xlsx from Google Sheets: a date with a time is returned to the full second. Before, it could be off by up to 0.43 seconds, because Google Sheets writes fewer digits.
- Reading needs less memory: with 1.9 million cells the peak of the process fell from about 405 to 285 MB for xlsx and from 410 to 360 MB for csv. The rows leave the WebAssembly module in chunks instead of one large JSON text, and cells and csv text are no longer held twice ([#16](https://github.com/10eputzen/excel-rs/issues/16)).
- Files downloaded from Google Sheets (xlsx, ods, csv) are part of the test suite ([#13](https://github.com/10eputzen/excel-rs/issues/13)).

## 0.5.2 – 2026-12-07

- xlsb: cells stored as compact records (written by some tools such as SheetJS, not by Excel) are read. Before, most of their values were empty ([#14](https://github.com/10eputzen/excel-rs/issues/14)). This comes with calamine 0.40.
- Dependencies: rust_xlsxwriter 0.105, zip and cfb updated.

## 0.5.1 – 2026-12-04

- Security: calamine 0.39 (advisory [RUSTSEC-2026-0628](https://rustsec.org/advisories/RUSTSEC-2026-0628): crafted xls, xlsb and ods files could panic or allocate without bound). The xls size check now opens the compound file with the same reader as calamine 0.39, so it checks the `Workbook` stream at the root, as calamine does.
- Rust: the core is ready for crates.io as [`excel-rs-core`](crates/core/README.md). Besides `read_sheet` it offers `check`, the size checks alone for programs that open files with calamine themselves, and `decode_text` and `detect_delimiter` for csv files. Writing is behind the default feature `write`. The npm package is unchanged.

## 0.5.0 – 2026-11-30

- **Changed (xlsx, xls, xlsb):** a time without a date (e.g. `08:30`) is returned as text `HH:MM` or `HH:MM:SS`. Before, it was a `Date` in 1899.
- **Changed (xlsx):** a whole number in a cell with a format of zeros only (e.g. `00000` for postal codes) is returned as text with its leading zeros, `"01067"` instead of `1067`.
- New schema option `locale: 'en'` for English error messages; German stays the default.
- **Changed:** without a `sheet` option the first visible worksheet is read. Before, a hidden first sheet (often lookup lists) was read. `sheet: 0` still reads the first sheet of the file.
- **Changed:** an HTML page or an "XML Spreadsheet 2003" file (web exports often save these as `.xls`) fails with `UNSUPPORTED_FORMAT`. Before, it was read as csv with the markup in one column. `detectFormat` returns `unknown` for it.
- New schema option `headerRow` for sheets with rows above the header, such as files written with `titleRows`.
- csv: a first line `sep=;` sets the delimiter and is no longer returned as a row; `readCsvHeader` follows it too.
- csv: UTF-16 without a byte order mark is read (before `UNSUPPORTED_FORMAT`).
- New `readSheetAsync`: reads in a worker thread, so the event loop stays free; `timeoutMs` (default 30 s) stops a read that takes too long with the new error code `TIMEOUT`.
- **Changed defaults:** `maxCells` is 2,000,000 (before 5,000,000) and `maxUncompressedBytes` 200 MiB (before 500 MiB). A file at the old limits took more than 6 seconds and 800 MB. Pass the options to read larger files.
- xlsx: a workbook with more shared strings than `maxCells` fails with `TOO_LARGE` before it is parsed. A file under 1 MB with 23 million tiny strings kept the reader busy for 14 seconds.
- xlsb: a record that claims to be longer than its part fails with `CORRUPT_FILE` before memory is reserved for it (a 4 KB file made the reader allocate 256 MB; found by the new fuzz target), and the shared strings are bounded as for xlsx.
- `writeXlsx` is faster for large sheets: about a third in the benchmark (2.6× faster than SheetJS, before 1.7×). The archive is compressed at a lower level, so files are about 5 % larger.
- The WebAssembly binary is built with SIMD and optimised with wasm-opt: about 10 % faster reads on the same file and a 16 % smaller binary. This needs WebAssembly SIMD, which every supported Node.js version has; the deprecated browser entry needs a browser from 2023 or later (Safari 16.4).
- Benchmarks read an xlsx file that is compressed and uses shared strings, like the files Excel saves. Such a file takes longer to read than the uncompressed one used before, for every library, so the read times in the table went up while the factors stayed about the same.

## 0.4.0 – 2026-11-27

- `writeXlsx` formatting: `protect` (sheet protection without a password), `headerStyle`, `rowStyles` and `cellStyles` (bold, font size, font color, fill, alignment) and `titleRows` with `mergeAcross` for rows above the header, e.g. a merged title. The new `CellStyle` and `TitleRow` types are exported. Sheets without these options are written as before.

## 0.3.1 – 2026-11-26

- Published through npm trusted publishing (no stored token); README badges. No code changes.

## 0.3.0 – 2026-11-26

- First npm release, as `@10eputzen/excel-rs` (npm does not accept the unscoped name). Imports change from `excel-rs` to `@10eputzen/excel-rs`; the API is unchanged.
- `readSheet(…, { schema })` returns `rowNumbers`: the Excel row number of each valid row, e.g. to point at duplicates.
- csv: blank lines are kept as empty rows, so row numbers in errors and `rowNumbers` match what Excel shows (before, every blank line shifted the following rows up by one).
- csv: a file whose first line has no delimiter is read as a single column. Before, a German one-column file with `-0,01` was split at the comma and read as `-0`.
- xlsx, xlsb and ods must start with the zip signature; other content fails with `CORRUPT_FILE` (a crafted 10 KB file made the parser allocate 4 GiB).
- `writeXlsx` is about 7× faster for large sheets (100,000 rows: 11 s → 1.6 s): the WebAssembly heap is reserved up front instead of growing in small steps, each of which made V8 run a full garbage collection.
- Tests: files saved by Microsoft Excel with golden results, property tests, fuzzing (weekly in CI), CI on Windows, benchmarks against SheetJS, exceljs and read-excel-file in the README.

## 0.2.0 – 2026-11-26

- `readSheet(bytes, { schema })`: finds columns by header (aliases, ignoring case and spaces), converts cells to string, number, integer, date or boolean (German notation for text: `1.234,56`, `31.12.2025`, `ja`/`nein`), checks required, min/max, pattern, allowed values and own rules, and returns valid rows as typed objects plus errors with row, cell and a German message.
- New entry `excel-rs/detect` (pure TypeScript, under 2 KB gzip, no WebAssembly): `detectFormat`, `readCsvHeader`, `missingColumns` for checks in the browser before an upload.
- `excel-rs/browser` is deprecated; it stays until a later major version.

## 0.1.0 – unreleased

- `readSheet`: read xlsx, xlsm, xls, xlsb, ods and csv (delimiter and encoding detection, BOM, Windows-1252).
- `writeXlsx`: write xlsx with bold, frozen, filterable header, column formats and fitted widths.
- Browser entry `excel-rs/browser`: same API as promises, lazy-loaded WebAssembly, works under a CSP with `'wasm-unsafe-eval'`.
- `ExcelError` with stable codes; limits for input size, uncompressed size, rows and cells, enforced before allocation (record scan for xls and ods); WebAssembly memory capped at 2 GiB.
