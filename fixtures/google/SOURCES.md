# Files downloaded from Google Sheets

One spreadsheet made for this test suite with invented data, downloaded from
Google Sheets on 2026-12-23 in each format. The files are unchanged.

`<file>.json` next to each file is the expected result of reading every sheet;
`crates/core/tests/golden.rs` compares against it.

| File | Covers |
| --- | --- |
| `sheets.xlsx` | dates, times, numbers, currency, booleans, errors, merged and empty cells, four sheets (one empty) |
| `sheets.ods` | the same |
| `sheets-en.csv` | first sheet, spreadsheet locale United States |
| `sheets-de.csv` | first sheet, spreadsheet locale Germany: decimal commas, but still `,` as delimiter |

What Google Sheets writes differently, so that the results differ between the
formats:

- xlsx: error values are stored as text (`#DIV/0!`), not as errors, so they are
  returned as text.
- xlsx: numbers have 10 significant digits. A date with a time is only exact to
  0.86 seconds and is returned rounded to the second. The ods file has the
  rounded value with milliseconds (`02:30:14.976`).
- ods: booleans are stored as the numbers 1 and 0, errors as empty text. A
  format such as `00000` is not applied (see the README).
- csv: values are written as they are displayed.
