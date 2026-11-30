//! Fuzzes the parsers behind the zip container. Random bytes fed to `read`
//! rarely get past the archive's checksums, so here the input replaces one
//! part (sheet, shared strings, workbook, styles, …) of a valid xlsx, xlsb or
//! ods file, stored uncompressed, and the result is read like any upload.
//! The first byte selects the template and the part.
#![no_main]

use std::io::{Cursor, Read, Write};

use excel_rs_core::{read_sheet, ReadOptions};
use libfuzzer_sys::fuzz_target;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

const XLSX: &[u8] = include_bytes!("../../fixtures/reference-libreoffice.xlsx");
const XLSB: &[u8] = include_bytes!("../../fixtures/reference-sheetjs.xlsb");
const ODS: &[u8] = include_bytes!("../../fixtures/reference-libreoffice.ods");

/// Template and the part the input replaces. Keep the order: the seed corpus
/// (`seed-corpus.sh`) uses the index as first byte.
const PARTS: &[(&[u8], &str)] = &[
    (XLSX, "xl/worksheets/sheet1.xml"),
    (XLSX, "xl/sharedStrings.xml"),
    (XLSX, "xl/workbook.xml"),
    (XLSX, "xl/styles.xml"),
    (XLSX, "xl/_rels/workbook.xml.rels"),
    (XLSB, "xl/worksheets/sheet1.bin"),
    (XLSB, "xl/workbook.bin"),
    (XLSB, "xl/styles.bin"),
    (ODS, "content.xml"),
];

fn replace_entry(archive: &[u8], name: &str, content: &[u8]) -> Vec<u8> {
    let mut src = zip::ZipArchive::new(Cursor::new(archive)).expect("template");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for i in 0..src.len() {
        let mut entry = src.by_index(i).expect("template entry");
        let entry_name = entry.name().expect("entry name").into_owned();
        if entry.is_dir() {
            continue;
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data).expect("template data");
        out.start_file(&entry_name, opts).expect("zip");
        out.write_all(if entry_name == name { content } else { &data })
            .expect("zip");
    }
    out.finish().expect("zip").into_inner()
}

fuzz_target!(
    init: {
        // As in `read`: a panic inside a parser dependency is handled by
        // `read_sheet`; a panic in this crate's own code aborts the run.
        std::panic::set_hook(Box::new(|info| {
            let in_dependency = info
                .location()
                .is_some_and(|l| l.file().contains(".cargo/registry") || l.file().contains(".cargo\\registry"));
            if !in_dependency || std::env::var_os("FUZZ_ABORT_ON_ANY_PANIC").is_some() {
                eprintln!("{info}");
                std::process::abort();
            }
        }));
    },
    |data: &[u8]| {
        let Some((&selector, content)) = data.split_first() else { return };
        let (template, part) = PARTS[selector as usize % PARTS.len()];
        // Small limits: with a valid container most inputs reach the grid
        // code, and a large grid per run would slow the fuzzer down.
        let opts = ReadOptions {
            max_rows: 10_000,
            max_cells: 50_000,
            ..Default::default()
        };
        let _ = read_sheet(&replace_entry(template, part, content), &opts);
    }
);
