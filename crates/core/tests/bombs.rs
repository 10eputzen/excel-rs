//! Small files that would make the parser allocate gigabytes must fail with
//! TOO_LARGE before that happens.

use std::io::{Cursor, Read, Write};

use excel_rs_core::{check, detect, read_sheet, ErrorCode, ReadOptions};
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

fn fixture(name: &str) -> Vec<u8> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/");
    std::fs::read(format!("{path}{name}")).expect("fixture")
}

/// Copies a zip archive, replacing one entry.
fn replace_entry(archive: &[u8], name: &str, content: &[u8]) -> Vec<u8> {
    let mut src = zip::ZipArchive::new(Cursor::new(archive)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for i in 0..src.len() {
        let mut entry = src.by_index(i).unwrap();
        let entry_name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        out.start_file(&entry_name, opts).unwrap();
        out.write_all(if entry_name == name { content } else { &data })
            .unwrap();
    }
    out.finish().unwrap().into_inner()
}

fn assert_too_large(bytes: &[u8], opts: &ReadOptions) {
    let err = read_sheet(bytes, opts).unwrap_err();
    assert_eq!(err.code, ErrorCode::TooLarge, "{}", err.message);
}

/// `read_sheet` and the public `check` reject the file alike.
fn assert_check_too_large(bytes: &[u8], opts: &ReadOptions) {
    assert_too_large(bytes, opts);
    let err = check(bytes, detect(bytes).unwrap(), &opts.limits()).unwrap_err();
    assert_eq!(err.code, ErrorCode::TooLarge, "check: {}", err.message);
}

#[test]
fn xlsx_repeating_one_cell() {
    let mut xml = String::from(
        r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1">"#,
    );
    for _ in 0..5_000 {
        xml.push_str(r#"<c r="A1"><v>1</v></c>"#);
    }
    xml.push_str("</row></sheetData></worksheet>");
    let bytes = replace_entry(
        &fixture("reference-libreoffice.xlsx"),
        "xl/worksheets/sheet1.xml",
        xml.as_bytes(),
    );
    let opts = ReadOptions {
        max_cells: 1_000,
        ..Default::default()
    };
    assert_too_large(&bytes, &opts);
}

/// Millions of tiny shared strings compress to a few hundred kilobytes, take
/// seconds to parse and hundreds of megabytes to hold.
#[test]
fn xlsx_shared_strings_bomb() {
    let sst = |items: usize, declared: usize| {
        let mut xml = format!(
            r#"<?xml version="1.0"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" uniqueCount="{declared}">"#
        );
        for _ in 0..items {
            xml.push_str("<si><t>a</t></si>");
        }
        xml.push_str("</sst>");
        xml
    };
    let with = |xml: &str| {
        replace_entry(
            &fixture("reference-libreoffice.xlsx"),
            "xl/sharedStrings.xml",
            xml.as_bytes(),
        )
    };
    let opts = ReadOptions {
        max_cells: 1_000,
        ..Default::default()
    };
    // more strings than cells allowed
    assert_check_too_large(&with(&sst(5_000, 5_000)), &opts);
    // the count is taken from the items, not from the declared number
    assert_check_too_large(&with(&sst(5_000, 1)), &opts);
    // a declared number alone makes the parser reserve memory for it
    assert_check_too_large(&with(&sst(1, 4_000_000_000)), &opts);
    // prefixed and empty items count too
    let prefixed = format!(
        r#"<x:sst xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{}</x:sst>"#,
        "<x:si/>".repeat(5_000)
    );
    assert_check_too_large(&with(&prefixed), &opts);
    // within the limit the file is read as before
    let ok = read_sheet(&fixture("reference-libreoffice.xlsx"), &opts).unwrap();
    assert!(!ok.rows.is_empty());
}

/// Copies a zip archive and adds one entry.
fn add_entry(archive: &[u8], name: &str, content: &[u8]) -> Vec<u8> {
    let mut src = zip::ZipArchive::new(Cursor::new(archive)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for i in 0..src.len() {
        let mut entry = src.by_index(i).unwrap();
        let entry_name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        out.start_file(&entry_name, opts).unwrap();
        out.write_all(&data).unwrap();
    }
    out.start_file(name, opts).unwrap();
    out.write_all(content).unwrap();
    out.finish().unwrap().into_inner()
}

/// A record that claims 256 MB makes the parser allocate that much before it
/// notices that the part is only a few bytes long (found by fuzzing).
#[test]
fn xlsb_record_longer_than_its_part() {
    let record = [0x01, 0xFF, 0xFF, 0xFF, 0x7F, 0, 0, 0];
    for part in [
        "xl/workbook.bin",
        "xl/styles.bin",
        "xl/worksheets/sheet1.bin",
    ] {
        let bytes = replace_entry(&fixture("reference-sheetjs.xlsb"), part, &record);
        let err = read_sheet(&bytes, &ReadOptions::default()).unwrap_err();
        assert_eq!(err.code, ErrorCode::CorruptFile, "{part}");
        assert!(
            err.message.contains("longer than its part"),
            "{part}: {}",
            err.message
        );
    }
}

/// calamine finds parts under names with backslashes too, and unescapes the
/// sheet targets of the relationships; the check has to follow both.
#[test]
fn xlsb_record_longer_than_its_part_under_other_names() {
    let record = [0x01, 0xFF, 0xFF, 0xFF, 0x7F, 0, 0, 0];
    let src = fixture("reference-sheetjs.xlsb");
    let sheet = "xl/worksheets/sheet1.bin";

    let backslash = rename_entry(&src, sheet, "xl\\worksheets\\sheet1.bin", Some(&record));

    let rels_name = "xl/_rels/workbook.bin.rels";
    let mut rels = String::new();
    zip::ZipArchive::new(Cursor::new(&src[..]))
        .unwrap()
        .by_name(rels_name)
        .unwrap()
        .read_to_string(&mut rels)
        .unwrap();
    assert!(rels.contains("worksheets/sheet1.bin"));
    let rels = rels.replace("worksheets/sheet1.bin", "worksheets/s&amp;1.bin");
    let escaped = replace_entry(&src, rels_name, rels.as_bytes());
    let escaped = rename_entry(&escaped, sheet, "xl/worksheets/s&1.bin", Some(&record));

    for (what, bytes) in [("backslash", backslash), ("escaped target", escaped)] {
        let err = read_sheet(&bytes, &ReadOptions::default()).unwrap_err();
        assert_eq!(err.code, ErrorCode::CorruptFile, "{what}");
        assert!(
            err.message.contains("longer than its part"),
            "{what}: {}",
            err.message
        );
    }
}

/// Since 0.41 calamine accepts relationships with a namespace prefix, so the
/// check has to find the sheets behind them as well.
#[test]
fn xlsb_record_longer_than_its_part_with_prefixed_relationships() {
    let record = [0x01, 0xFF, 0xFF, 0xFF, 0x7F, 0, 0, 0];
    let src = fixture("reference-sheetjs.xlsb");
    let rels_name = "xl/_rels/workbook.bin.rels";
    let mut rels = String::new();
    zip::ZipArchive::new(Cursor::new(&src[..]))
        .unwrap()
        .by_name(rels_name)
        .unwrap()
        .read_to_string(&mut rels)
        .unwrap();
    let rels = rels
        .replace("<Relationship", "<p:Relationship")
        .replace("</Relationship", "</p:Relationship")
        .replace("xmlns=", "xmlns:p=");
    let prefixed = replace_entry(&src, rels_name, rels.as_bytes());
    assert!(read_sheet(&prefixed, &ReadOptions::default()).is_ok());

    let bytes = replace_entry(&prefixed, "xl/worksheets/sheet1.bin", &record);
    let err = read_sheet(&bytes, &ReadOptions::default()).unwrap_err();
    assert_eq!(err.code, ErrorCode::CorruptFile);
    assert!(
        err.message.contains("longer than its part"),
        "{}",
        err.message
    );
}

/// Copies a zip archive, renaming one entry and optionally replacing its content.
fn rename_entry(archive: &[u8], from: &str, to: &str, content: Option<&[u8]>) -> Vec<u8> {
    let mut src = zip::ZipArchive::new(Cursor::new(archive)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for i in 0..src.len() {
        let mut entry = src.by_index(i).unwrap();
        let entry_name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        if entry_name == from {
            out.start_file(to, opts).unwrap();
            out.write_all(content.unwrap_or(&data)).unwrap();
        } else {
            out.start_file(&entry_name, opts).unwrap();
            out.write_all(&data).unwrap();
        }
    }
    out.finish().unwrap().into_inner()
}

#[test]
fn xlsb_shared_strings_bomb() {
    // BrtBeginSst (count, unique count), then empty BrtSSTItem records
    let mut sst = vec![0x9F, 0x01, 8, 0, 0, 0, 0, 0, 0, 0, 0];
    for _ in 0..5_000 {
        sst.extend([0x13, 5, 0, 0, 0, 0, 0]);
    }
    let bytes = add_entry(
        &fixture("reference-sheetjs.xlsb"),
        "xl/sharedStrings.bin",
        &sst,
    );
    let opts = ReadOptions {
        max_cells: 1_000,
        ..Default::default()
    };
    assert_check_too_large(&bytes, &opts);
    let roomy = ReadOptions {
        max_cells: 10_000,
        ..Default::default()
    };
    assert!(read_sheet(&bytes, &roomy).is_ok());
}

#[test]
fn ods_repeated_rows_and_columns() {
    let xml = r#"<?xml version="1.0"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:spreadsheet>
<table:table table:name="Daten"><table:table-row table:number-rows-repeated="1000000"><table:table-cell table:number-columns-repeated="16384" office:value-type="float" office:value="1"><text:p>1</text:p></table:table-cell></table:table-row></table:table>
</office:spreadsheet></office:body></office:document-content>"#;
    let bytes = replace_entry(
        &fixture("reference-libreoffice.ods"),
        "content.xml",
        xml.as_bytes(),
    );
    assert!(bytes.len() < 50_000);
    assert_check_too_large(&bytes, &ReadOptions::default());
}

#[test]
fn ods_trailing_empty_repeats_are_fine() {
    // LibreOffice writes huge repeat counts for the empty rest of a sheet.
    let xml = r#"<?xml version="1.0"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:spreadsheet>
<table:table table:name="Daten"><table:table-row><table:table-cell office:value-type="string"><text:p>a</text:p></table:table-cell><table:table-cell table:number-columns-repeated="16383"/></table:table-row><table:table-row table:number-rows-repeated="1048575"><table:table-cell table:number-columns-repeated="16384"/></table:table-row></table:table>
</office:spreadsheet></office:body></office:document-content>"#;
    let bytes = replace_entry(
        &fixture("reference-libreoffice.ods"),
        "content.xml",
        xml.as_bytes(),
    );
    let data = read_sheet(&bytes, &ReadOptions::default()).unwrap();
    assert_eq!(data.rows.len(), 1);
}

/// Minimal BIFF8 workbook: globals with one BoundSheet8 per entry of
/// `sheets` (all pointing at the same worksheet), then the worksheet records.
fn xls(sheets: usize, worksheet: &[(u16, Vec<u8>)]) -> Vec<u8> {
    compound(&[("/Workbook", &xls_stream(sheets, worksheet))])
}

/// A compound file with the given streams, created in this order.
fn compound(streams: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cfb = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    for (path, data) in streams {
        if let Some((dir, _)) = path.rsplit_once('/').filter(|(d, _)| !d.is_empty()) {
            cfb.create_storage_all(dir).unwrap();
        }
        cfb.create_stream(path).unwrap().write_all(data).unwrap();
    }
    cfb.into_inner().into_inner()
}

fn xls_stream(sheets: usize, worksheet: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let record = |out: &mut Vec<u8>, typ: u16, data: &[u8]| {
        out.extend_from_slice(&typ.to_le_bytes());
        out.extend_from_slice(&(data.len() as u16).to_le_bytes());
        out.extend_from_slice(data);
    };
    let bof = [0x00, 0x06, 0x05, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    // BoundSheet8: offset (patched below), state, type, name length 1, flags, "S"
    let bound_sheet = |offset: u32| {
        let mut d = offset.to_le_bytes().to_vec();
        d.extend_from_slice(&[0, 0, 1, 0, b'S']);
        d
    };
    let globals_len = 4 + bof.len() + sheets * (4 + bound_sheet(0).len()) + 4;
    let mut stream = Vec::new();
    record(&mut stream, 0x0809, &bof);
    for _ in 0..sheets {
        record(&mut stream, 0x0085, &bound_sheet(globals_len as u32));
    }
    record(&mut stream, 0x000A, &[]);
    assert_eq!(stream.len(), globals_len);
    let mut sheet_bof = bof;
    sheet_bof[2] = 0x10;
    record(&mut stream, 0x0809, &sheet_bof);
    for (typ, data) in worksheet {
        record(&mut stream, *typ, data);
    }
    record(&mut stream, 0x000A, &[]);
    stream
}

fn number(row: u16, col: u16) -> (u16, Vec<u8>) {
    let mut d = row.to_le_bytes().to_vec();
    d.extend_from_slice(&col.to_le_bytes());
    d.extend_from_slice(&[0, 0]);
    d.extend_from_slice(&1.0f64.to_le_bytes());
    (0x0203, d)
}

#[test]
fn xls_far_away_cell() {
    // 65536 × 256 cells from two records.
    let bytes = xls(1, &[number(0, 0), number(0xFFFF, 0xFF)]);
    assert_check_too_large(&bytes, &ReadOptions::default());
}

#[test]
fn xls_dimensions_record() {
    // Dimensions claiming 1,000,000 × 255 cells: calamine reserves that up front.
    let mut d = 0u32.to_le_bytes().to_vec();
    d.extend_from_slice(&1_000_000u32.to_le_bytes());
    d.extend_from_slice(&0u16.to_le_bytes());
    d.extend_from_slice(&255u16.to_le_bytes());
    d.extend_from_slice(&[0, 0]);
    let bytes = xls(1, &[(0x0200, d)]);
    assert_check_too_large(&bytes, &ReadOptions::default());
}

#[test]
fn xls_dimensions_start_after_end() {
    // First row 10, last row 5: calamine's size computation wraps around.
    let mut d = 10u32.to_le_bytes().to_vec();
    d.extend_from_slice(&5u32.to_le_bytes());
    d.extend_from_slice(&0u16.to_le_bytes());
    d.extend_from_slice(&1u16.to_le_bytes());
    d.extend_from_slice(&[0, 0]);
    let bytes = xls(1, &[(0x0200, d)]);
    assert_check_too_large(&bytes, &ReadOptions::default());
}

#[test]
fn xls_workbook_stream_chosen_like_calamine() {
    // calamine opens the Workbook stream at the root and ignores one in a
    // storage. The prescan must check that stream, not the nested one.
    let big = xls_stream(1, &[number(0, 0), number(0xFFFF, 0xFF)]);
    let small = xls_stream(1, &[number(0, 0)]);
    let bytes = compound(&[("/A/Workbook", &small), ("/Workbook", &big)]);
    assert_check_too_large(&bytes, &ReadOptions::default());

    let bytes = compound(&[("/A/Workbook", &big), ("/Workbook", &small)]);
    let sheet = read_sheet(&bytes, &ReadOptions::default()).unwrap();
    assert_eq!(sheet.rows.len(), 1, "calamine read the root stream");
}

#[test]
fn xls_cyclic_directory_chain() {
    let mut bytes = xls(1, &[number(0, 0)]);
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let dir_start = u32_at(&bytes, 48);
    let first_fat = u32_at(&bytes, 76) as usize;
    let sector = 1usize << u16::from_le_bytes([bytes[30], bytes[31]]);
    let entry = sector + first_fat * sector + dir_start as usize * 4;
    assert_eq!(
        u32_at(&bytes, entry),
        0xFFFF_FFFE,
        "end of the directory chain"
    );
    bytes[entry..entry + 4].copy_from_slice(&dir_start.to_le_bytes());
    let err = read_sheet(&bytes, &ReadOptions::default()).unwrap_err();
    assert_eq!(err.code, ErrorCode::CorruptFile, "{}", err.message);
}

#[test]
fn xls_fat_sector_listed_twice() {
    // Repeating FAT sectors in the DIFAT would multiply calamine's FAT table.
    let mut bytes = xls(1, &[number(0, 0)]);
    assert_eq!(bytes[76..80], [0; 4], "first FAT sector is sector 0");
    bytes[80..84].copy_from_slice(&1u32.to_le_bytes());
    bytes[84..88].copy_from_slice(&1u32.to_le_bytes());
    let err = read_sheet(&bytes, &ReadOptions::default()).unwrap_err();
    assert_eq!(err.code, ErrorCode::CorruptFile, "{}", err.message);
}

#[test]
fn xls_difat_padded_with_sector_zero() {
    // Some writers pad the DIFAT with zeros instead of FREE_SECTOR. Since
    // cfb 0.17 these repeats of sector 0 are skipped, not read again, so the
    // FAT stays one sector.
    let mut bytes = xls(1, &[number(0, 0)]);
    assert_eq!(bytes[76..80], [0; 4], "first FAT sector is sector 0");
    bytes[80..512].fill(0);
    let sheet = read_sheet(&bytes, &ReadOptions::default()).unwrap();
    assert_eq!(sheet.rows.len(), 1);
}

#[test]
fn xls_unreadable_workbook_does_not_fall_back_to_book() {
    let stream = xls_stream(1, &[number(0, 0)]);
    let mut bytes = compound(&[("/Workbook", &stream), ("/Book", &stream)]);
    let name: Vec<u8> = "Workbook"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let entry = bytes
        .windows(name.len())
        .position(|w| w == name.as_slice())
        .unwrap();
    bytes[entry + 116..entry + 120].copy_from_slice(&0xFFFF_FF00u32.to_le_bytes());
    let err = read_sheet(&bytes, &ReadOptions::default()).unwrap_err();
    assert_eq!(err.code, ErrorCode::CorruptFile, "{}", err.message);
}

#[test]
fn xls_sheet_listed_many_times() {
    // 2,000 × 100 cells is fine once, but 100 BoundSheet8 entries point at it.
    let bytes = xls(100, &[number(0, 0), number(1_999, 99)]);
    assert_check_too_large(&bytes, &ReadOptions::default());
    let once = xls(1, &[number(0, 0), number(1_999, 99)]);
    let err = read_sheet(&once, &ReadOptions::default()).err();
    assert!(
        err.as_ref().is_none_or(|e| e.code != ErrorCode::TooLarge),
        "{err:?}"
    );
}

#[test]
fn xls_not_a_compound_file() {
    let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    bytes.extend_from_slice(&[0; 600]);
    let err = read_sheet(&bytes, &ReadOptions::default()).unwrap_err();
    assert_eq!(err.code, ErrorCode::CorruptFile);
}

#[test]
fn ods_invalid_or_duplicate_repeat_attribute() {
    let doc = |row_attrs: &str| {
        format!(
            r#"<?xml version="1.0"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:spreadsheet>
<table:table table:name="Daten"><table:table-row {row_attrs}><table:table-cell table:number-columns-repeated="16384" office:value-type="float" office:value="1"><text:p>1</text:p></table:table-cell></table:table-row></table:table>
</office:spreadsheet></office:body></office:document-content>"#
        )
    };
    let ods = fixture("reference-libreoffice.ods");
    // Unparseable count: rejected, not read as 1.
    let bytes = replace_entry(
        &ods,
        "content.xml",
        doc(r#"table:number-rows-repeated="1e6""#).as_bytes(),
    );
    assert_eq!(
        read_sheet(&bytes, &ReadOptions::default())
            .unwrap_err()
            .code,
        ErrorCode::CorruptFile
    );
    // Duplicate attribute: the first one counts, as in the parser.
    let dup = r#"table:number-rows-repeated="1000000" table:number-rows-repeated="1""#;
    let bytes = replace_entry(&ods, "content.xml", doc(dup).as_bytes());
    assert_check_too_large(&bytes, &ReadOptions::default());
    // Entity-encoded digits are decoded before counting.
    let bytes = replace_entry(
        &ods,
        "content.xml",
        doc(r#"table:number-rows-repeated="&#49;000000""#).as_bytes(),
    );
    assert_check_too_large(&bytes, &ReadOptions::default());
}

#[test]
fn files_found_by_fuzzing_fail_fast() {
    use excel_rs_core::Format;
    // An OLE container with a cyclic sector chain, read as xlsx: calamine's
    // own OLE reader allocated 4 GiB for it.
    let bytes = fixture("broken/ole-sector-cycle.xlsx");
    for format in [
        Some(Format::Xlsx),
        Some(Format::Xlsb),
        Some(Format::Ods),
        None,
    ] {
        let opts = ReadOptions {
            format,
            ..Default::default()
        };
        let err = read_sheet(&bytes, &opts).unwrap_err();
        assert!(
            matches!(err.code, ErrorCode::CorruptFile | ErrorCode::TooLarge),
            "{format:?}: {err:?}"
        );
    }
    let err = read_sheet(
        &fixture("broken/xlsb-missing-relationship.xlsb"),
        &ReadOptions::default(),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::CorruptFile);
}
