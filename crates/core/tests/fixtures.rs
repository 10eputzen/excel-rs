use excel_rs_core::{read_sheet, write_xlsx_json, ReadOptions, SheetSelector, Value};

fn fixture(name: &str) -> Vec<u8> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/");
    std::fs::read(format!("{path}{name}")).expect("fixture")
}

#[test]
fn reads_reference_files() {
    for file in [
        "reference-sheetjs.xlsx",
        "reference-sheetjs.xls",
        "reference-libreoffice.xlsx",
        "reference-libreoffice.xls",
        "reference-libreoffice.ods",
        "reference-sheetjs.xlsb",
    ] {
        let data = read_sheet(&fixture(file), &ReadOptions::default()).unwrap();
        assert_eq!(data.sheet_names, ["Daten", "Zweite"], "{file}");
        assert_eq!(data.rows.len(), 4, "{file}");
        assert_eq!(
            data.rows[1][0],
            Value::String("Größe Äpfel ß €".into()),
            "{file}"
        );
        assert_eq!(data.rows[1][1], Value::Number(1234.56), "{file}");
        // 2024-02-29T00:00:00Z
        assert_eq!(data.rows[1][2], Value::Date(1_709_164_800_000.0), "{file}");
        assert_eq!(data.rows[1][3], Value::Bool(true), "{file}");
        assert_eq!(data.rows[1][4], Value::Number(2469.12), "{file}");
        assert_eq!(data.rows[3][5], Value::String("Ende".into()), "{file}");
    }
}

#[test]
fn xls_with_end_of_chain_fat_padding_is_read() {
    // SheetJS pads the last FAT sector with end-of-chain instead of free
    // entries. cfb 0.16 (calamine 0.39, excel-rs 0.5.1) rejected that as
    // "Malformed FAT"; cfb 0.17 (0.5.2) reads it. Guards the next cfb update.
    let bytes = fixture("reference-sheetjs.xls");
    excel_rs_core::check::check_xls(&bytes, 1_000, 1_000).unwrap();
    let data = read_sheet(&bytes, &ReadOptions::default()).unwrap();
    assert_eq!(data.sheet_names, ["Daten", "Zweite"]);
}

#[test]
fn selects_sheet_by_name() {
    let opts = ReadOptions {
        sheet: SheetSelector::Name("Zweite".into()),
        ..Default::default()
    };
    let data = read_sheet(&fixture("reference-libreoffice.xlsx"), &opts).unwrap();
    assert_eq!(
        data.rows,
        vec![vec![Value::String("x".into())], vec![Value::Number(1.0)]]
    );
}

#[test]
fn write_then_read() {
    let json = r#"[{"name":"S","columns":[{"header":"a"},{"header":"d","format":"date"}],
        "rows":[["ä",{"d":1709164800000}],[1.5,null]]}]"#;
    let bytes = write_xlsx_json(json).unwrap();
    let data = read_sheet(&bytes, &ReadOptions::default()).unwrap();
    assert_eq!(
        data.rows,
        vec![
            vec![Value::String("a".into()), Value::String("d".into())],
            vec![Value::String("ä".into()), Value::Date(1_709_164_800_000.0)],
            vec![Value::Number(1.5), Value::Empty],
        ]
    );
}

#[test]
fn custom_number_format_longer_than_excel_allows_is_rejected() {
    // Fuzz finding: 256 `[` in a column format overflowed calamine's bracket
    // counter when the written file was read back. Excel allows 255 chars.
    let ok = "[".repeat(255);
    let json =
        format!(r#"[{{"name":"S","columns":[{{"header":"a","format":"{ok}"}}],"rows":[[1]]}}]"#);
    let bytes = write_xlsx_json(&json).unwrap();
    read_sheet(&bytes, &ReadOptions::default()).unwrap();

    let long = "[".repeat(256);
    let json =
        format!(r#"[{{"name":"S","columns":[{{"header":"a","format":"{long}"}}],"rows":[[1]]}}]"#);
    let err = write_xlsx_json(&json).unwrap_err();
    assert_eq!(err.code, excel_rs_core::ErrorCode::InvalidInput);
    assert!(err.message.contains("255"), "{}", err.message);
}

#[test]
fn truncated_input_is_an_error_not_a_panic() {
    // Known parser panic on this prefix; must surface as CORRUPT_FILE.
    let xls = fixture("reference-libreoffice.xls");
    let err = read_sheet(&xls[..513], &ReadOptions::default()).unwrap_err();
    assert_eq!(err.code, excel_rs_core::ErrorCode::CorruptFile);

    for file in [
        "reference-libreoffice.xlsx",
        "reference-libreoffice.xls",
        "reference-libreoffice.ods",
        "reference-sheetjs.xlsb",
        "reference-sheetjs.xls",
    ] {
        let bytes = fixture(file);
        for len in (0..bytes.len()).step_by(97) {
            let _ = read_sheet(&bytes[..len], &ReadOptions::default());
        }
    }
}

#[test]
fn far_away_cell_is_rejected_before_allocation() {
    // Two cells, A1 and XFD5000: the dense result would have 82 million cells.
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "a").unwrap();
    ws.write_string(4999, 16_383, "z").unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    assert!(bytes.len() < 10_000);
    let err = read_sheet(&bytes, &ReadOptions::default()).unwrap_err();
    assert_eq!(err.code, excel_rs_core::ErrorCode::TooLarge);
}
