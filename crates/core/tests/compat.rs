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
