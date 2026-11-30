/**
 * Checks a sheet against a schema: finds the columns by their header, converts
 * every cell to the column type and collects errors with messages for the user, so
 * an app can show a preview before it writes anything.
 */
import { ExcelError } from './common';
import type { Cell } from './common';
import { normalizeHeader as normalize } from './detect';
import { cellText, formatDate, formatNumber, isEmpty, toBoolean, toDate, toNumber } from './convert';

export type ColumnType = 'string' | 'number' | 'integer' | 'date' | 'boolean';

type ValueOf<T extends ColumnType> = T extends 'string'
  ? string
  : T extends 'number' | 'integer'
    ? number
    : T extends 'date'
      ? Date
      : boolean;

export interface ColumnRule<T extends ColumnType = ColumnType> {
  /** Header text in the header row; compared ignoring case and extra spaces. */
  header: string;
  /** Other header texts that name the same column. */
  aliases?: readonly string[];
  /** Default `string`. */
  type?: T;
  /** The column must exist and no cell may be empty. */
  required?: boolean;
  /** Smallest value (number, integer, date) or shortest length (string). */
  min?: number | Date;
  /** Largest value (number, integer, date) or longest length (string). */
  max?: number | Date;
  /** The text of the cell must match. */
  pattern?: RegExp;
  /** Allowed values. Text is matched ignoring case and returned as listed here. */
  values?: readonly (string | number | boolean)[];
  /** Decimal separator of numbers written as text, as in csv files. Default `,`. */
  decimal?: ',' | '.';
  /** Own check after all others pass: return a message to reject the value. */
  validate?: (value: ValueOf<T>) => string | null | undefined;
}

type RuleOf<T extends ColumnType> = Omit<ColumnRule<T>, 'type'> & { type: T };

/** A column rule; the `type` decides what `validate` receives. */
export type AnyColumnRule =
  | (Omit<ColumnRule<'string'>, 'type'> & { type?: 'string' })
  | RuleOf<'number'>
  | RuleOf<'integer'>
  | RuleOf<'date'>
  | RuleOf<'boolean'>;

/** Column rules by the property name the value gets in each row object. */
export type Schema = Record<string, AnyColumnRule>;

type TypeOf<R> = R extends { type: infer T extends ColumnType } ? T : 'string';
type RowValue<R> = R extends { required: true } ? ValueOf<TypeOf<R>> : ValueOf<TypeOf<R>> | null;

/** A row as an object; optional columns are `null` when empty or missing. */
export type SchemaRow<S extends Schema> = { [K in keyof S]: RowValue<S[K]> };

export type SchemaErrorCode =
  | 'MISSING_COLUMN'
  | 'REQUIRED'
  | 'INVALID_TYPE'
  | 'BELOW_MIN'
  | 'ABOVE_MAX'
  | 'PATTERN'
  | 'NOT_ALLOWED'
  | 'CUSTOM';

export interface SchemaError {
  /** Row number as Excel shows it: the header is row 1, or `headerRow`. */
  row: number;
  /** Header of the column as written in the schema. */
  column: string;
  /** Cell address such as `B7`; missing for `MISSING_COLUMN`. */
  cell?: string;
  code: SchemaErrorCode;
  /** Message for the user, in German or, with `locale: 'en'`, in English. */
  message: string;
}

export interface SchemaResult<S extends Schema> {
  /** Rows without errors, in file order. Completely empty rows are skipped. */
  rows: SchemaRow<S>[];
  /**
   * Excel row number of each entry in `rows` (same index; the header is row 1).
   * Use it to point at a row, e.g. for duplicates found after the read.
   */
  rowNumbers: number[];
  /** At most `maxErrors` errors, in file order. */
  errors: SchemaError[];
  /** True when more errors were found than `errors` holds. */
  errorsTruncated: boolean;
  /** Number of data rows read, with and without errors (empty rows not counted). */
  rowCount: number;
}

const TYPES: readonly ColumnType[] = ['string', 'number', 'integer', 'date', 'boolean'];

/** Language of the messages in `errors`. */
export type Locale = 'de' | 'en';
export const LOCALES: readonly Locale[] = ['de', 'en'];

/** `2025-12-31`, and ` 14:30` if the time is not midnight. Never throws, unlike `toISOString`. */
function isoDate(d: Date): string {
  const p = (n: number, width = 2) => String(n).padStart(width, '0');
  const day = `${p(d.getUTCFullYear(), 4)}-${p(d.getUTCMonth() + 1)}-${p(d.getUTCDate())}`;
  return d.getTime() % 86_400_000 === 0 ? day : `${day} ${p(d.getUTCHours())}:${p(d.getUTCMinutes())}`;
}

/** The message texts of one language. `q` puts a name or value in quotes. */
interface Texts {
  q: (s: string) => string;
  missing: (column: string) => string;
  empty: (column: string) => string;
  notA: Record<ColumnType, string>;
  shorter: (n: string) => string;
  longer: (n: string) => string;
  before: (date: string) => string;
  after: (date: string) => string;
  less: (n: string) => string;
  greater: (n: string) => string;
  pattern: string;
  notAllowed: (list: string) => string;
  number: (n: number) => string;
  date: (d: Date) => string;
  bool: (b: boolean) => string;
}

const TEXTS: Record<Locale, Texts> = {
  de: {
    q: (s) => `„${s}“`,
    missing: (c) => `Die Spalte ${c} fehlt.`,
    empty: (c) => `${c} darf nicht leer sein.`,
    notA: {
      string: 'ist kein Text',
      number: 'ist keine Zahl',
      integer: 'ist keine ganze Zahl',
      date: 'ist kein gültiges Datum',
      boolean: 'ist kein Ja/Nein-Wert',
    },
    shorter: (n) => `ist kürzer als ${n} Zeichen`,
    longer: (n) => `ist länger als ${n} Zeichen`,
    before: (d) => `liegt vor dem ${d}`,
    after: (d) => `liegt nach dem ${d}`,
    less: (n) => `ist kleiner als ${n}`,
    greater: (n) => `ist größer als ${n}`,
    pattern: 'hat nicht das erwartete Format',
    notAllowed: (list) => `ist nicht erlaubt (erlaubt: ${list})`,
    number: formatNumber,
    date: formatDate,
    bool: (b) => (b ? 'WAHR' : 'FALSCH'),
  },
  en: {
    q: (s) => `"${s}"`,
    missing: (c) => `Column ${c} is missing.`,
    empty: (c) => `${c} must not be empty.`,
    notA: {
      string: 'is not text',
      number: 'is not a number',
      integer: 'is not a whole number',
      date: 'is not a valid date',
      boolean: 'is not a yes/no value',
    },
    shorter: (n) => `is shorter than ${n} characters`,
    longer: (n) => `is longer than ${n} characters`,
    before: (d) => `is before ${d}`,
    after: (d) => `is after ${d}`,
    less: (n) => `is less than ${n}`,
    greater: (n) => `is greater than ${n}`,
    pattern: 'does not have the expected format',
    notAllowed: (list) => `is not allowed (allowed: ${list})`,
    number: String,
    date: isoDate,
    bool: (b) => (b ? 'TRUE' : 'FALSE'),
  },
};

/** Throws INVALID_INPUT for a schema that cannot be applied. */
export function validateSchema(schema: unknown): asserts schema is Schema {
  const fail = (msg: string) => {
    throw new ExcelError('INVALID_INPUT', `schema: ${msg}`);
  };
  if (schema === null || typeof schema !== 'object' || Array.isArray(schema)) fail('must be an object');
  const entries = Object.entries(schema as Record<string, unknown>);
  if (entries.length === 0) fail('has no columns');
  for (const [key, rule] of entries) {
    if (key === '__proto__') fail('__proto__ is not allowed as a column key');
    if (rule === null || typeof rule !== 'object') fail(`${key} must be an object`);
    const r = rule as ColumnRule;
    if (typeof r.header !== 'string' || normalize(r.header) === '') fail(`${key}.header must be a non-empty string`);
    if (r.aliases !== undefined && (!Array.isArray(r.aliases) || r.aliases.some((a) => typeof a !== 'string'))) {
      fail(`${key}.aliases must be an array of strings`);
    }
    if (r.type !== undefined && !TYPES.includes(r.type)) fail(`${key}.type must be one of ${TYPES.join(', ')}`);
    for (const bound of ['min', 'max'] as const) {
      const b = r[bound];
      if (b === undefined) continue;
      if ((r.type ?? 'string') === 'boolean') fail(`${key}.${bound} is not supported for boolean columns`);
      const ok = r.type === 'date' ? b instanceof Date && !Number.isNaN(b.getTime()) : Number.isFinite(b);
      if (!ok) fail(`${key}.${bound} must be a ${r.type === 'date' ? 'valid Date' : 'finite number'}`);
    }
    if (r.pattern !== undefined && !(r.pattern instanceof RegExp)) fail(`${key}.pattern must be a RegExp`);
    if (r.values !== undefined && !Array.isArray(r.values)) fail(`${key}.values must be an array`);
    if (r.decimal !== undefined && r.decimal !== ',' && r.decimal !== '.') fail(`${key}.decimal must be "," or "."`);
    if (r.validate !== undefined && typeof r.validate !== 'function') fail(`${key}.validate must be a function`);
  }
}

/** Applies a validated schema to sheet rows; `headerRow` is the Excel row number of the header. */
export function applySchema<S extends Schema>(
  rows: Cell[][],
  schema: S,
  maxErrors: number,
  headerRow = 1,
  locale: Locale = 'de',
): SchemaResult<S> {
  const t = TEXTS[locale];
  const result: SchemaResult<S> = { rows: [], rowNumbers: [], errors: [], errorsTruncated: false, rowCount: 0 };
  const report = (e: SchemaError) => {
    if (result.errors.length < maxErrors) result.errors.push(e);
    else result.errorsTruncated = true;
  };
  const columns = findColumns(rows[headerRow - 1] ?? [], schema);
  let missing = false;
  for (const [key, index] of columns) {
    const rule = schema[key]!;
    if (index === -1 && rule.required) {
      missing = true;
      report({ row: headerRow, column: rule.header, code: 'MISSING_COLUMN', message: t.missing(t.q(rule.header)) });
    }
  }
  if (missing) return result;

  for (let r = headerRow; r < rows.length; r++) {
    const cells = rows[r]!;
    if (cells.every(isEmpty)) continue;
    result.rowCount++;
    const row: Record<string, unknown> = {};
    let ok = true;
    for (const [key, index] of columns) {
      const rule = schema[key]!;
      const cell = index === -1 ? null : (cells[index] ?? null);
      const checked = checkCell(cell, rule, key, t);
      if ('value' in checked) {
        row[key] = checked.value;
      } else {
        ok = false;
        report({ row: r + 1, column: rule.header, cell: `${columnLetter(index)}${r + 1}`, ...checked });
      }
    }
    if (ok) {
      result.rows.push(row as SchemaRow<S>);
      result.rowNumbers.push(r + 1);
    }
  }
  return result;
}

/** Column index of each schema key, -1 if the header is missing. First match wins. */
function findColumns(header: Cell[], schema: Schema): [string, number][] {
  const names = header.map((h) => normalize(cellText(h)));
  return Object.entries(schema).map(([key, rule]) => {
    const wanted = [rule.header, ...(rule.aliases ?? [])].map(normalize);
    return [key, names.findIndex((n) => n !== '' && wanted.includes(n))];
  });
}

type Failure = { code: SchemaErrorCode; message: string };
type Checked = { value: unknown } | Failure;

/** The converted value, or the reason the cell is rejected. */
function checkCell(cell: Cell, rule: AnyColumnRule, key: string, t: Texts): Checked {
  const name = t.q(rule.header);
  if (isEmpty(cell)) {
    return rule.required ? fail('REQUIRED', t.empty(name)) : { value: null };
  }
  const type = rule.type ?? 'string';
  const value = convert(cell, type, rule.decimal ?? ',');
  const shown = t.q(shorten(display(cell, t)));
  if (value === undefined) return fail('INVALID_TYPE', `${name}: ${shown} ${t.notA[type]}.`);

  const size = type === 'string' ? (value as string).length : (value as number | Date).valueOf();
  if (rule.min !== undefined && size < rule.min.valueOf()) {
    return fail('BELOW_MIN', `${name}: ${shown} ${outOfRange(type, 'min', rule.min, t)}.`);
  }
  if (rule.max !== undefined && size > rule.max.valueOf()) {
    return fail('ABOVE_MAX', `${name}: ${shown} ${outOfRange(type, 'max', rule.max, t)}.`);
  }
  if (rule.pattern !== undefined) {
    rule.pattern.lastIndex = 0;
    if (!rule.pattern.test(type === 'string' ? (value as string) : cellText(cell))) {
      return fail('PATTERN', `${name}: ${shown} ${t.pattern}.`);
    }
  }
  let out = value;
  if (rule.values !== undefined) {
    const match = rule.values.find((a) => sameValue(a, value));
    if (match === undefined) {
      const list = rule.values.slice(0, 10).map((a) => t.q(display(a, t))).join(', ');
      const more = rule.values.length > 10 ? ', …' : '';
      return fail('NOT_ALLOWED', `${name}: ${shown} ${t.notAllowed(list + more)}.`);
    }
    // Text matches are returned as listed; a number listed for a text column stays text.
    if (typeof match === typeof value) out = match;
  }
  let custom: unknown;
  try {
    custom = rule.validate?.(out as never);
  } catch (err) {
    // A failing check is a bug in the app, not in the file: abort with a clear error.
    const e = new ExcelError('INVALID_INPUT', `schema: ${key}.validate threw: ${err instanceof Error ? err.message : String(err)}`);
    (e as { cause?: unknown }).cause = err;
    throw e;
  }
  if (typeof custom === 'string' && custom !== '') return fail('CUSTOM', `${name}: ${custom}`);
  return { value: out };
}

/** „ist kleiner als 5“, „ist kürzer als 3 Zeichen“, „liegt vor dem 01.01.2025“. */
function outOfRange(type: ColumnType, side: 'min' | 'max', bound: number | Date, t: Texts): string {
  const min = side === 'min';
  if (type === 'date') return (min ? t.before : t.after)(t.date(new Date(bound.valueOf())));
  const n = t.number(Number(bound));
  if (type === 'string') return (min ? t.shorter : t.longer)(n);
  return (min ? t.less : t.greater)(n);
}

function convert(cell: Cell, type: ColumnType, decimal: ',' | '.'): unknown {
  switch (type) {
    case 'string':
      return cellText(cell);
    case 'number':
      return toNumber(cell, decimal);
    case 'integer': {
      const n = toNumber(cell, decimal);
      return n !== undefined && Number.isSafeInteger(n) ? n : undefined;
    }
    case 'date':
      return toDate(cell);
    case 'boolean':
      return toBoolean(cell);
  }
}

function sameValue(allowed: string | number | boolean, value: unknown): boolean {
  if (typeof value === 'string') return String(allowed).toLowerCase() === value.toLowerCase();
  return allowed === value;
}

/** A value as the user knows it from the sheet, in the notation of the language. */
function display(v: Cell, t: Texts): string {
  if (typeof v === 'number') return t.number(v);
  if (v instanceof Date) return t.date(v);
  if (typeof v === 'boolean') return t.bool(v);
  return cellText(v);
}

function fail(code: SchemaErrorCode, message: string): Failure {
  return { code, message };
}

function shorten(s: string): string {
  return s.length > 40 ? `${s.slice(0, 39)}…` : s;
}

/** 0 → A, 25 → Z, 26 → AA. */
function columnLetter(index: number): string {
  if (index < 0) return '';
  let s = '';
  for (let n = index + 1; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
  return s;
}
