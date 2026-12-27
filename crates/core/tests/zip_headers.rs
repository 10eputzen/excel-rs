//! A zip archive describes each entry twice: in front of its data (local
//! header) and in the central directory. Some writers disagree with themselves
//! in fields that do not affect the content; such files must be read. Any other
//! contradiction must still fail, because two readers could see different data.

use std::borrow::Cow;
use std::io::Cursor;

use excel_rs_core::{align_zip_headers, read_sheet, ErrorCode, ReadOptions, SheetData};

const LOCAL_FLAGS: usize = 6;
const LOCAL_TIME: usize = 10;
const LOCAL_CRC: usize = 14;
const LOCAL_COMPRESSED: usize = 18;
const LOCAL_UNCOMPRESSED: usize = 22;
const LOCAL_NAME: usize = 30;

const WORKBOOKS: [&str; 5] = [
    "reference-libreoffice.xlsx",
    "reference-libreoffice.ods",
    "reference-sheetjs.xlsx",
    "reference-sheetjs.xlsb",
    "google/sheets.xlsx",
];

fn fixture(name: &str) -> Vec<u8> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/");
    std::fs::read(format!("{path}{name}")).expect("fixture")
}

fn read(bytes: &[u8]) -> excel_rs_core::Result<SheetData> {
    read_sheet(bytes, &ReadOptions::default())
}

/// Changes the local header of every entry; gets the archive and its offset.
fn edit_local_headers(bytes: &[u8], edit: impl Fn(&mut [u8], usize)) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let starts: Vec<usize> = (0..archive.len())
        .map(|i| archive.by_index_raw(i).unwrap().header_start() as usize)
        .collect();
    let mut out = bytes.to_vec();
    for start in starts {
        edit(&mut out, start);
    }
    out
}

/// The clock is read once per header, so the times differ by a tick now and then.
fn other_time(bytes: &mut [u8], start: usize) {
    bytes[start + LOCAL_TIME] ^= 1;
}

/// A streaming writer: sizes and checksum follow the data and are zero in the
/// local header, which says so with flag bit 3.
fn streamed(bytes: &mut [u8], start: usize) {
    bytes[start + LOCAL_FLAGS] |= 8;
    bytes[start + LOCAL_CRC..start + LOCAL_UNCOMPRESSED + 4].fill(0);
}

#[test]
fn different_modification_times_are_read() {
    for name in WORKBOOKS {
        let original = fixture(name);
        let bytes = edit_local_headers(&original, other_time);
        assert_ne!(bytes, original);
        assert_eq!(read(&bytes).expect(name), read(&original).unwrap());
    }
}

#[test]
fn data_descriptor_flag_only_in_local_header_is_read() {
    for name in WORKBOOKS {
        let original = fixture(name);
        let bytes = edit_local_headers(&original, |b, at| {
            streamed(b, at);
            other_time(b, at);
        });
        assert_eq!(read(&bytes).expect(name), read(&original).unwrap());
    }
}

#[test]
fn contradicting_content_still_fails() {
    type Edit = fn(&mut [u8], usize);
    let edits: [(&str, Edit); 6] = [
        ("name", |b, at| b[at + LOCAL_NAME] ^= 1),
        ("checksum", |b, at| b[at + LOCAL_CRC] ^= 1),
        ("compressed size", |b, at| b[at + LOCAL_COMPRESSED] ^= 1),
        ("uncompressed size", |b, at| b[at + LOCAL_UNCOMPRESSED] ^= 1),
        ("encryption flag", |b, at| b[at + LOCAL_FLAGS] ^= 1),
        // Zero sizes without the flag that explains them.
        ("missing sizes", |b, at| {
            streamed(b, at);
            b[at + LOCAL_FLAGS] &= !8;
        }),
    ];
    for (what, edit) in edits {
        // Also together with a harmless difference, which must not hide it.
        for time_differs in [false, true] {
            let bytes = edit_local_headers(&fixture("reference-libreoffice.xlsx"), |b, at| {
                edit(b, at);
                if time_differs {
                    other_time(b, at);
                }
            });
            let err = read(&bytes).expect_err(what);
            assert_eq!(err.code, ErrorCode::CorruptFile, "{what}: {}", err.message);
        }
    }
}

#[test]
fn other_files_are_returned_without_a_copy() {
    let not_zip = ["reference-libreoffice.xls", "german-excel.csv"];
    for name in WORKBOOKS.into_iter().chain(not_zip) {
        let bytes = fixture(name);
        assert!(matches!(
            align_zip_headers(&bytes).unwrap(),
            Cow::Borrowed(_)
        ));
    }
}
