use std::io::Cursor;

use calamine::{
    Data, DataRef, Ods, Range, Reader, Sheet, SheetType, SheetVisible, Xls, Xlsb, Xlsx,
};

use crate::check::{check, Limits};
use crate::csv_read::{read_csv, CsvOptions};
use crate::detect::{detect, Format};
use crate::error::{Error, ErrorCode, Result};
use crate::value::{civil_to_unix_ms, parse_iso_datetime, parse_iso_duration, Value};
use crate::zip_headers::align_zip_headers;

/// Which worksheet to read.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum SheetSelector {
    #[default]
    First,
    Name(String),
    Index(usize),
}

/// Options for [`read_sheet`]. Limits protect against oversized and malicious files.
#[derive(Debug, Clone)]
pub struct ReadOptions {
    /// `None` = detect from content.
    pub format: Option<Format>,
    pub sheet: SheetSelector,
    pub csv: CsvOptions,
    /// Maximum input size in bytes.
    pub max_bytes: usize,
    /// Maximum total uncompressed size of zip-based formats (xlsx, xlsb, ods).
    pub max_uncompressed_bytes: u64,
    /// Maximum number of rows in the result.
    pub max_rows: usize,
    /// Maximum number of cells (rows × columns) in the result; also the
    /// maximum number of shared strings of an xlsx workbook.
    pub max_cells: usize,
}

impl ReadOptions {
    /// The limits of these options, as [`check`](crate::check()) takes them.
    pub fn limits(&self) -> Limits {
        Limits {
            max_bytes: self.max_bytes,
            max_uncompressed_bytes: self.max_uncompressed_bytes,
            max_rows: self.max_rows,
            max_cells: self.max_cells,
        }
    }
}

impl Default for ReadOptions {
    fn default() -> Self {
        let limits = Limits::default();
        ReadOptions {
            format: None,
            sheet: SheetSelector::First,
            csv: CsvOptions::default(),
            max_bytes: limits.max_bytes,
            max_uncompressed_bytes: limits.max_uncompressed_bytes,
            max_rows: limits.max_rows,
            max_cells: limits.max_cells,
        }
    }
}

/// Result of [`read_sheet`]: all sheet names and the rows of the selected sheet.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetData {
    pub sheet_names: Vec<String>,
    pub sheet: String,
    pub rows: Vec<Vec<Value>>,
}

/// Reads one worksheet. Rows start at A1; every row has the same length.
/// Formulas yield their last calculated value.
pub fn read_sheet(bytes: &[u8], opts: &ReadOptions) -> Result<SheetData> {
    // Parsers may panic on malformed input. Natively the panic is turned into
    // CORRUPT_FILE; on wasm32 (panic = abort) the JavaScript wrapper handles the trap.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        read_sheet_inner(bytes, opts)
    }))
    .unwrap_or_else(|_| Err(Error::corrupt("malformed file")))
}

fn read_sheet_inner(bytes: &[u8], opts: &ReadOptions) -> Result<SheetData> {
    // Before detection, so an oversized input fails the same way whatever it holds.
    if bytes.len() > opts.max_bytes {
        return Err(Error::too_large(format!(
            "input exceeds {} bytes",
            opts.max_bytes
        )));
    }
    let format = match opts.format {
        Some(f) => f,
        None => detect(bytes)?,
    };
    check(bytes, format, &opts.limits())?;
    match format {
        Format::Csv => {
            if !matches!(opts.sheet, SheetSelector::First | SheetSelector::Index(0)) {
                return Err(Error::new(
                    ErrorCode::SheetNotFound,
                    "csv files have a single sheet",
                ));
            }
            let rows = read_csv(bytes, &opts.csv, opts.max_rows, opts.max_cells)?;
            Ok(SheetData {
                sheet_names: vec!["Sheet1".into()],
                sheet: "Sheet1".into(),
                rows,
            })
        }
        Format::Xlsx => read_xlsx(&align_zip_headers(bytes)?, opts),
        Format::Xlsb => read_xlsb(&align_zip_headers(bytes)?, opts),
        Format::Xls => from_workbook(Xls::new(Cursor::new(bytes)).map_err(Error::corrupt)?, opts),
        Format::Ods => {
            let bytes = align_zip_headers(bytes)?;
            from_workbook(
                Ods::new(Cursor::new(&*bytes)).map_err(Error::corrupt)?,
                opts,
            )
        }
    }
}

fn from_workbook<RS, R>(mut wb: R, opts: &ReadOptions) -> Result<SheetData>
where
    RS: std::io::Read + std::io::Seek,
    R: Reader<RS>,
    R::Error: std::fmt::Display,
{
    let sheet_names = wb.sheet_names();
    let sheet = select_sheet(wb.sheets_metadata(), &opts.sheet)?;
    let range = wb.worksheet_range(&sheet).map_err(Error::corrupt)?;
    let rows = range_to_rows(&range, opts)?;
    Ok(SheetData {
        sheet_names,
        sheet,
        rows,
    })
}

/// xlsx and xlsb are read cell by cell, so the limits apply before a dense grid
/// is allocated (a tiny file can reference cell XFD1048576).
fn read_xlsx(bytes: &[u8], opts: &ReadOptions) -> Result<SheetData> {
    let mut wb = Xlsx::new(Cursor::new(bytes)).map_err(Error::corrupt)?;
    let sheet_names = wb.sheet_names();
    let sheet = select_sheet(wb.sheets_metadata(), &opts.sheet)?;
    let mut reader = wb.worksheet_cells_reader(&sheet).map_err(Error::corrupt)?;
    // Per style: the width of a number format made of zeros only ("00000").
    let zero_pad: Vec<Option<usize>> = reader
        .styles()
        .iter()
        .map(|style| zero_pad_width(&style.number_format.as_ref()?.format_code))
        .collect();
    let mut grid = Grid::new(opts);
    while let Some((cell, style)) = reader.next_cell_with_style_id().map_err(Error::corrupt)? {
        let width = zero_pad.get(style).copied().flatten();
        let value = match (width, cell.get_value()) {
            (Some(width), DataRef::Int(i)) => zero_padded(*i as f64, width),
            (Some(width), DataRef::Float(f)) => zero_padded(*f, width),
            _ => None,
        };
        let value = value.unwrap_or_else(|| convert_ref(cell.get_value()));
        grid.push(cell.get_position(), value)?;
    }
    Ok(SheetData {
        sheet_names,
        sheet,
        rows: grid.into_rows(),
    })
}

/// The number of digits of a format such as `00000` (postal codes, article
/// numbers). Such a cell shows leading zeros that the number does not have.
fn zero_pad_width(format: &str) -> Option<usize> {
    (format.len() >= 2 && format.bytes().all(|b| b == b'0')).then_some(format.len())
}

/// A whole, non-negative number as text with leading zeros, as the cell shows it.
fn zero_padded(n: f64, width: usize) -> Option<Value> {
    (n >= 0.0 && n.is_sign_positive() && n.fract() == 0.0 && n < 1e15)
        .then(|| Value::String(format!("{n:0width$}")))
}

/// A time of day (a date cell without a date, e.g. `08:30`) as text: `HH:MM`,
/// or `HH:MM:SS` if it has seconds. As a date it would lie in 1899.
fn time_of_day(dt: &calamine::ExcelDateTime) -> Option<Value> {
    let fraction = dt.as_f64();
    // Serial 0 is left as it was (a date cell showing `00.01.1900`). In the
    // 1904 date system a serial below 1 is a moment on 1904-01-01, a real
    // date; there the year is not before 1900.
    let before_epoch = dt.to_ymd_hms_milli().0 < 1900;
    if dt.is_duration() || !(fraction > 0.0 && fraction < 1.0) || !before_epoch {
        return None;
    }
    Some(time_text(fraction * 86_400.0))
}

/// Seconds since midnight as `HH:MM` or `HH:MM:SS`.
fn time_text(seconds: f64) -> Value {
    let seconds = (seconds.round() as u32).min(86_399);
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    Value::String(if s == 0 {
        format!("{h:02}:{m:02}")
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    })
}

/// A time in an ods file, which stores times of day and durations alike: below 24
/// hours it is a time of day, otherwise a duration as a number of days.
fn iso_duration(text: &str) -> Value {
    match parse_iso_duration(text) {
        Some(s) if (0.0..86_400.0).contains(&s) => time_text(s),
        Some(s) => Value::Number(s / 86_400.0),
        None => Value::String(text.to_owned()),
    }
}

fn read_xlsb(bytes: &[u8], opts: &ReadOptions) -> Result<SheetData> {
    let mut wb = Xlsb::new(Cursor::new(bytes)).map_err(Error::corrupt)?;
    let sheet_names = wb.sheet_names();
    let sheet = select_sheet(wb.sheets_metadata(), &opts.sheet)?;
    let mut reader = wb.worksheet_cells_reader(&sheet).map_err(Error::corrupt)?;
    let mut grid = Grid::new(opts);
    while let Some(cell) = reader.next_cell().map_err(Error::corrupt)? {
        grid.push(cell.get_position(), convert_ref(cell.get_value()))?;
    }
    Ok(SheetData {
        sheet_names,
        sheet,
        rows: grid.into_rows(),
    })
}

/// Collects the cells row by row and enforces the row and cell limits on the
/// dense result size before it grows. Rows are only as long as their last
/// cell until the end, so the cells are never held twice.
struct Grid {
    rows: Vec<Vec<Value>>,
    seen: usize,
    cols: usize,
    max_rows: usize,
    max_cells: usize,
}

impl Grid {
    fn new(opts: &ReadOptions) -> Self {
        Grid {
            rows: Vec::new(),
            seen: 0,
            cols: 0,
            max_rows: opts.max_rows,
            max_cells: opts.max_cells,
        }
    }

    fn push(&mut self, (r, c): (u32, u32), value: Value) -> Result<()> {
        // Every cell record counts, also empty and repeated ones, so a file
        // that repeats one cell millions of times stops early.
        self.seen += 1;
        if self.seen > self.max_cells {
            return Err(Error::too_large(format!(
                "more than {} cells",
                self.max_cells
            )));
        }
        if value == Value::Empty {
            return Ok(());
        }
        let (r, c) = (r as usize, c as usize);
        let rows = self.rows.len().max(r + 1);
        self.cols = self.cols.max(c + 1);
        check_limits(rows, self.cols, self.max_rows, self.max_cells)?;
        if rows > self.rows.len() {
            self.rows.resize_with(rows, Vec::new);
        }
        let row = &mut self.rows[r];
        if row.is_empty() {
            // Most rows are as long as the longest so far.
            row.reserve_exact(self.cols);
        }
        if c >= row.len() {
            row.resize(c + 1, Value::Empty);
        }
        row[c] = value;
        Ok(())
    }

    fn into_rows(mut self) -> Vec<Vec<Value>> {
        for row in &mut self.rows {
            row.reserve_exact(self.cols - row.len());
            row.resize(self.cols, Value::Empty);
        }
        self.rows
    }
}

fn check_limits(rows: usize, cols: usize, max_rows: usize, max_cells: usize) -> Result<()> {
    if rows > max_rows {
        return Err(Error::too_large(format!("more than {max_rows} rows")));
    }
    if rows.saturating_mul(cols) > max_cells {
        return Err(Error::too_large(format!("more than {max_cells} cells")));
    }
    Ok(())
}

/// Without a selector the first visible worksheet is read, as a user sees it
/// when the file opens; hidden sheets often hold lookup lists. If no sheet
/// qualifies, the first one is read. Index and name address all sheets.
fn select_sheet(sheets: &[Sheet], sel: &SheetSelector) -> Result<String> {
    let found = match sel {
        SheetSelector::First => sheets
            .iter()
            .find(|s| s.visible == SheetVisible::Visible && s.typ == SheetType::WorkSheet)
            .or(sheets.first()),
        SheetSelector::Index(i) => sheets.get(*i),
        SheetSelector::Name(n) => sheets.iter().find(|s| s.name == *n),
    };
    found.map(|s| s.name.clone()).ok_or_else(|| {
        let what = match sel {
            SheetSelector::First => "workbook has no sheets".to_string(),
            SheetSelector::Index(i) => format!("no sheet at index {i}"),
            SheetSelector::Name(n) => format!("no sheet named '{n}'"),
        };
        Error::new(ErrorCode::SheetNotFound, what)
    })
}

/// xls and ods: calamine has already built the dense range; `prescan` bounded
/// its size before parsing.
fn range_to_rows(range: &Range<Data>, opts: &ReadOptions) -> Result<Vec<Vec<Value>>> {
    let Some((end_row, end_col)) = range.end() else {
        return Ok(Vec::new());
    };
    let rows = end_row as usize + 1;
    let cols = end_col as usize + 1;
    if rows > opts.max_rows {
        return Err(Error::too_large(format!(
            "more than {} rows",
            opts.max_rows
        )));
    }
    if rows.saturating_mul(cols) > opts.max_cells {
        return Err(Error::too_large(format!(
            "more than {} cells",
            opts.max_cells
        )));
    }
    let mut out = vec![vec![Value::Empty; cols]; rows];
    let (r0, c0) = range.start().unwrap_or((0, 0));
    for (r, c, data) in range.used_cells() {
        out[r + r0 as usize][c + c0 as usize] = convert(data);
    }
    Ok(out)
}

fn convert(data: &Data) -> Value {
    match data {
        Data::Empty | Data::Error(_) => Value::Empty,
        Data::Int(i) => Value::Number(*i as f64),
        Data::Float(f) => Value::Number(*f),
        Data::String(s) => Value::String(s.clone()),
        Data::Bool(b) => Value::Bool(*b),
        Data::DateTime(dt) if dt.is_duration() => Value::Number(dt.as_f64()),
        Data::DateTime(dt) => {
            time_of_day(dt).unwrap_or_else(|| Value::Date(excel_datetime_to_ms(dt)))
        }
        Data::DateTimeIso(s) => parse_iso_datetime(s)
            .map(Value::Date)
            .unwrap_or_else(|| Value::String(s.clone())),
        Data::DurationIso(s) => iso_duration(s),
    }
}

fn convert_ref(data: &DataRef<'_>) -> Value {
    match data {
        DataRef::Empty | DataRef::Error(_) => Value::Empty,
        DataRef::Int(i) => Value::Number(*i as f64),
        DataRef::Float(f) => Value::Number(*f),
        DataRef::String(s) => Value::String(s.clone()),
        DataRef::SharedString(s) => Value::String((*s).to_owned()),
        DataRef::Bool(b) => Value::Bool(*b),
        DataRef::DateTime(dt) if dt.is_duration() => Value::Number(dt.as_f64()),
        DataRef::DateTime(dt) => {
            time_of_day(dt).unwrap_or_else(|| Value::Date(excel_datetime_to_ms(dt)))
        }
        DataRef::DateTimeIso(s) => parse_iso_datetime(s)
            .map(Value::Date)
            .unwrap_or_else(|| Value::String(s.clone())),
        DataRef::DurationIso(s) => iso_duration(s),
    }
}

/// Uses calamine's conversion so the workbook's 1900/1904 date system is respected.
fn excel_datetime_to_ms(dt: &calamine::ExcelDateTime) -> f64 {
    let (y, mo, d, h, mi, s, ms) = dt.to_ymd_hms_milli();
    let exact = civil_to_unix_ms(y as i64, mo as u32, d as u32)
        + ((h as f64 * 60.0 + mi as f64) * 60.0 + s as f64) * 1000.0
        + ms as f64;
    // Google Sheets writes 10 significant digits, five of them after the point: steps of
    // 0.86 seconds, so the milliseconds only show the rounding.
    let days = dt.as_f64();
    if (days * 1e5).round() / 1e5 == days {
        (exact / 1000.0).round() * 1000.0
    } else {
        exact
    }
}
