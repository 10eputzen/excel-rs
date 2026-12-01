//! Files as real programs and exports produce them, beyond the reference fixtures.

use excel_rs_core::{read_sheet, ErrorCode, ReadOptions, SheetSelector, Value};
use rust_xlsxwriter::Workbook;

fn text(rows: &[Vec<Value>]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| {
            row.iter()
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    Value::Empty => String::new(),
                    other => format!("{other:?}"),
                })
                .collect()
        })
        .collect()
}

/// Web exports often save an HTML table or "XML Spreadsheet 2003" with the
/// extension .xls. Read as csv, the markup landed in a single column.
#[test]
fn html_and_xml_are_not_read_as_csv() {
    let files: [&[u8]; 4] = [
        b"<html><body><table><tr><td>Name</td><td>Ort</td></tr></table></body></html>",
        b"\xEF\xBB\xBF<?xml version=\"1.0\"?>\r\n<?mso-application progid=\"Excel.Sheet\"?>\r\n<Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\"></Workbook>",
        b"\r\n  <!DOCTYPE html>\n<html></html>",
        b"<TABLE><TR><TD>1</TD></TR></TABLE>",
    ];
    for bytes in files {
        let err = read_sheet(bytes, &ReadOptions::default()).unwrap_err();
        assert_eq!(err.code, ErrorCode::UnsupportedFormat, "{}", err.message);
    }
    // A csv file may still start with "<".
    let data = read_sheet(b"<5;Name\n<10;Ort\n", &ReadOptions::default()).unwrap();
    assert_eq!(text(&data.rows), [["<5", "Name"], ["<10", "Ort"]]);
}

#[test]
fn csv_in_utf16_without_byte_order_mark() {
    let csv = "Name;Ort\r\nMüller;Köln\r\n";
    let le: Vec<u8> = csv.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let be: Vec<u8> = csv.encode_utf16().flat_map(u16::to_be_bytes).collect();
    for bytes in [le, be] {
        let data = read_sheet(&bytes, &ReadOptions::default()).unwrap();
        assert_eq!(text(&data.rows), [["Name", "Ort"], ["Müller", "Köln"]]);
    }
}

/// Excel writes and understands `sep=;` as the first line; it is not data.
#[test]
fn csv_sep_line_names_the_delimiter() {
    let data = read_sheet(b"sep=;\r\nName;Wert\r\na,b;1\r\n", &ReadOptions::default()).unwrap();
    assert_eq!(text(&data.rows), [["Name", "Wert"], ["a,b", "1"]]);

    let data = read_sheet(b"SEP=|\nName|Wert\na;b|1", &ReadOptions::default()).unwrap();
    assert_eq!(text(&data.rows), [["Name", "Wert"], ["a;b", "1"]]);

    // An explicit delimiter wins, the line is still not data.
    let mut opts = ReadOptions::default();
    opts.csv.delimiter = Some(b',');
    let data = read_sheet(b"sep=;\nName,Wert\na;b,1\n", &opts).unwrap();
    assert_eq!(text(&data.rows), [["Name", "Wert"], ["a;b", "1"]]);

    // Only an exact hint with a known delimiter counts.
    let data = read_sheet(b"sep=:\nx;y\n", &ReadOptions::default()).unwrap();
    assert_eq!(data.rows.len(), 2);
    let data = read_sheet(b"sep=;;\nx;y\n", &ReadOptions::default()).unwrap();
    assert_eq!(data.rows.len(), 2);
}

/// A hidden first sheet (often lookup lists) is not what the user sees when
/// the file opens.
#[test]
fn first_visible_sheet_is_the_default() {
    let mut wb = Workbook::new();
    let lists = wb.add_worksheet();
    lists.set_name("Listen").unwrap();
    lists.write_string(0, 0, "intern").unwrap();
    lists.set_hidden(true);
    let data = wb.add_worksheet();
    data.set_name("Daten").unwrap();
    data.write_string(0, 0, "sichtbar").unwrap();
    data.set_active(true);
    let bytes = wb.save_to_buffer().unwrap();

    let res = read_sheet(&bytes, &ReadOptions::default()).unwrap();
    assert_eq!(res.sheet, "Daten");
    assert_eq!(res.sheet_names, ["Listen", "Daten"]);
    assert_eq!(text(&res.rows), [["sichtbar"]]);

    // Index and name still address every sheet.
    for sheet in [
        SheetSelector::Index(0),
        SheetSelector::Name("Listen".into()),
    ] {
        let opts = ReadOptions {
            sheet,
            ..Default::default()
        };
        assert_eq!(read_sheet(&bytes, &opts).unwrap().sheet, "Listen");
    }
}

/// A time without a date came back as a date in 1899; a postal code with the
/// format `00000` lost its leading zero.
#[test]
fn times_of_day_and_leading_zeros_as_the_cell_shows_them() {
    use rust_xlsxwriter::Format;
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let fmt = |code: &str| Format::new().set_num_format(code);
    ws.write_number_with_format(0, 0, 0.5, &fmt("h:mm"))
        .unwrap();
    ws.write_number_with_format(1, 0, 0.354178240740741, &fmt("hh:mm:ss"))
        .unwrap();
    ws.write_number_with_format(2, 0, 0.99999, &fmt("hh:mm:ss"))
        .unwrap();
    ws.write_number_with_format(3, 0, 46000.5, &fmt("dd.mm.yyyy hh:mm"))
        .unwrap();
    ws.write_number_with_format(4, 0, 1.5, &fmt("[h]:mm"))
        .unwrap();
    ws.write_number_with_format(0, 1, 1067.0, &fmt("00000"))
        .unwrap();
    ws.write_number_with_format(1, 1, 123456.0, &fmt("00000"))
        .unwrap();
    ws.write_number_with_format(2, 1, 12.5, &fmt("00000"))
        .unwrap();
    ws.write_number_with_format(3, 1, -7.0, &fmt("00000"))
        .unwrap();
    ws.write_number_with_format(4, 1, 7.0, &fmt("0")).unwrap();
    ws.write_number_with_format(5, 0, 0.0, &fmt("dd.mm.yyyy"))
        .unwrap();
    ws.write_number_with_format(5, 1, -0.0, &fmt("00000"))
        .unwrap();
    let bytes = wb.save_to_buffer().unwrap();

    let rows = read_sheet(&bytes, &ReadOptions::default()).unwrap().rows;
    let s = |text: &str| Value::String(text.into());
    assert_eq!(rows[0][0], s("12:00"));
    assert_eq!(rows[1][0], s("08:30:01"));
    assert_eq!(rows[2][0], s("23:59:59"));
    assert!(matches!(rows[3][0], Value::Date(_)), "{:?}", rows[3][0]);
    assert_eq!(rows[4][0], Value::Number(1.5));
    assert_eq!(rows[0][1], s("01067"));
    assert_eq!(rows[1][1], s("123456"));
    assert_eq!(rows[2][1], Value::Number(12.5));
    assert_eq!(rows[3][1], Value::Number(-7.0));
    assert_eq!(rows[4][1], Value::Number(7.0));
    assert!(matches!(rows[5][0], Value::Date(_)), "{:?}", rows[5][0]);
    assert!(matches!(rows[5][1], Value::Number(_)), "{:?}", rows[5][1]);
}

#[test]
fn text_encoding_is_reported() {
    use excel_rs_core::{decode_text, TextEncoding};
    assert_eq!(decode_text(b"a;b"), ("a;b".into(), TextEncoding::Utf8));
    assert_eq!(
        decode_text(b"\xEF\xBB\xBFa;\xC3\xA4"),
        ("a;ä".into(), TextEncoding::Utf8Bom)
    );
    assert_eq!(
        decode_text(b"a;\xE4\x80"),
        ("a;ä€".into(), TextEncoding::Windows1252)
    );
    assert_eq!(
        decode_text(b"\xFF\xFEa\0;\0b\0"),
        ("a;b".into(), TextEncoding::Utf16Le { bom: true })
    );
    assert_eq!(
        decode_text(b"\0a\0;\0b\0\n"),
        ("a;b\n".into(), TextEncoding::Utf16Be { bom: false })
    );
}
