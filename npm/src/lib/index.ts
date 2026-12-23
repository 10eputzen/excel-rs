/**
 * excel-rs for Node.js: read xlsx, xls, xlsb, ods and csv; write xlsx.
 * Synchronous API; the WebAssembly module is loaded on first use.
 */
import { Worker } from 'node:worker_threads';
import path from 'node:path';
import { ExcelError, addRows, checkInput, parseSheet, readSheetWith, toExcelError, writeXlsxWith } from './common';
import type { Cell, ReadOptions, SheetResult, SheetSpec, WasmApi } from './common';
import { LOCALES, applySchema, validateSchema } from './schema';
import type { Locale, Schema, SchemaResult } from './schema';
import type { WorkerReply } from './worker';

export { ExcelError } from './common';
export type { Cell, CellStyle, ColumnSpec, ErrorCode, InputFormat, ReadOptions, SheetResult, SheetSpec, TitleRow } from './common';
export type {
  AnyColumnRule,
  ColumnRule,
  ColumnType,
  Locale,
  Schema,
  SchemaError,
  SchemaErrorCode,
  SchemaResult,
  SchemaRow,
} from './schema';

/** Options of `readSheet` with a schema. */
export interface SchemaReadOptions<S extends Schema> extends ReadOptions {
  /** Columns to read, found by their header in the header row. */
  schema: S;
  /** Errors to collect at most. Default 1,000. */
  maxErrors?: number;
  /** Row that holds the headers, as Excel numbers it. Default 1; the rows above (e.g. a title) are ignored. */
  headerRow?: number;
  /** Language of the error messages. Default `de`. With `en`, numbers and dates in messages are written `1.5` and `2025-12-31`. */
  locale?: Locale;
}

let api: WasmApi | undefined;
const load = (): WasmApi => (api ??= require('../../wasm/node/excel_rs_wasm.js') as WasmApi);

/**
 * Reads one sheet of a spreadsheet file.
 * Formula cells yield their last calculated value; csv cells are always strings.
 *
 * With `schema`, the first row is the header and every further row becomes an
 * object with converted values; cells that break a rule end up in `errors`
 * with a German message instead.
 */
export function readSheet<S extends Schema>(input: Uint8Array | ArrayBuffer, options: SchemaReadOptions<S>): SchemaResult<S>;
export function readSheet(input: Uint8Array | ArrayBuffer, options?: ReadOptions): SheetResult;
export function readSheet(
  input: Uint8Array | ArrayBuffer,
  options: ReadOptions | SchemaReadOptions<Schema> = {},
): SheetResult | SchemaResult<Schema> {
  if (options === null || typeof options !== 'object' || !('schema' in options)) {
    return readSheetWith(load(), input, options);
  }
  const { schema, maxErrors = 1000, headerRow = 1, locale = 'de', ...readOptions } = options;
  checkSchemaOptions(headerRow, locale);
  validateSchema(schema);
  if (!Number.isSafeInteger(maxErrors) || maxErrors < 0) {
    throw new ExcelError('INVALID_INPUT', 'maxErrors must be a non-negative integer');
  }
  return applySchema(readSheetWith(load(), input, readOptions).rows, schema, maxErrors, headerRow, locale);
}

function checkSchemaOptions(headerRow: number, locale: Locale): void {
  if (!Number.isSafeInteger(headerRow) || headerRow < 1) {
    throw new ExcelError('INVALID_INPUT', 'headerRow must be a positive integer');
  }
  if (!LOCALES.includes(locale)) throw new ExcelError('INVALID_INPUT', 'locale must be "de" or "en"');
}

/** Extra option of `readSheetAsync`. */
export interface AsyncOptions {
  /** Give up after this many milliseconds with `TIMEOUT`. Default 30,000; `0` waits without limit. */
  timeoutMs?: number;
}

/**
 * Like `readSheet`, but the file is read in a worker thread: the event loop
 * stays free, a read that takes longer than `timeoutMs` is stopped, and the
 * memory of the reader is released when the call ends. Each call starts its
 * own thread (a few milliseconds), so for small files `readSheet` is faster.
 * A `schema` is applied on the calling thread after the read.
 */
export function readSheetAsync<S extends Schema>(
  input: Uint8Array | ArrayBuffer,
  options: SchemaReadOptions<S> & AsyncOptions,
): Promise<SchemaResult<S>>;
export function readSheetAsync(input: Uint8Array | ArrayBuffer, options?: ReadOptions & AsyncOptions): Promise<SheetResult>;
export async function readSheetAsync(
  input: Uint8Array | ArrayBuffer,
  options: (ReadOptions | SchemaReadOptions<Schema>) & AsyncOptions = {},
): Promise<SheetResult | SchemaResult<Schema>> {
  if (options === null || typeof options !== 'object') throw new ExcelError('INVALID_INPUT', 'options must be an object');
  const { timeoutMs = 30_000, ...rest } = options;
  // Timers take at most 2^31 - 1 ms; Node.js runs a longer one after 1 ms.
  if (!Number.isSafeInteger(timeoutMs) || timeoutMs < 0 || timeoutMs > 2_147_483_647) {
    throw new ExcelError('INVALID_INPUT', 'timeoutMs must be an integer from 0 to 2147483647');
  }
  if (!('schema' in rest)) return readInWorker(checkInput(input, rest), rest, timeoutMs);
  const { schema, maxErrors = 1000, headerRow = 1, locale = 'de', ...readOptions } = rest;
  checkSchemaOptions(headerRow, locale);
  validateSchema(schema);
  if (!Number.isSafeInteger(maxErrors) || maxErrors < 0) {
    throw new ExcelError('INVALID_INPUT', 'maxErrors must be a non-negative integer');
  }
  const { rows } = await readInWorker(checkInput(input, readOptions), readOptions, timeoutMs);
  return applySchema(rows, schema, maxErrors, headerRow, locale);
}

/** Runs the reader in a worker thread and resolves with its result. */
function readInWorker(bytes: Uint8Array, options: ReadOptions, timeoutMs: number): Promise<SheetResult> {
  return new Promise((resolve, reject) => {
    // The thread gets its own copy of exactly these bytes (not of a larger
    // buffer they may be a view of); the caller's buffer stays usable.
    const copy = new Uint8Array(bytes);
    const worker = new Worker(path.join(__dirname, 'worker.js'), {
      workerData: { bytes: copy, options: JSON.stringify(options) },
      transferList: [copy.buffer],
    });
    let settled = false;
    const finish = (fn: () => void) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      void worker.terminate();
      fn();
    };
    const timer = timeoutMs
      ? setTimeout(() => finish(() => reject(new ExcelError('TIMEOUT', `reading took longer than ${timeoutMs} ms`))), timeoutMs)
      : undefined;
    worker.once('message', (reply: WorkerReply) =>
      finish(() => {
        if ('head' in reply) {
          const rows: Cell[][] = [];
          reply.chunks.forEach((json, i) => {
            reply.chunks[i] = ''; // not needed any more once parsed
            addRows(rows, json);
          });
          resolve(parseSheet(reply.head, rows));
        } else if ('error' in reply) reject(toExcelError(reply.error));
        else reject(new ExcelError('CORRUPT_FILE', `internal error: ${reply.trap}`));
      }),
    );
    // Out of memory in the thread, or a thread that ends without an answer.
    worker.once('error', (err: Error & { code?: string }) =>
      finish(() =>
        reject(
          // Not a problem of the file: a bundler left the worker script out.
          err.code === 'MODULE_NOT_FOUND'
            ? new Error(`excel-rs: readSheetAsync cannot load its worker script (${err.message}). Keep the package external when bundling.`)
            : new ExcelError('CORRUPT_FILE', `internal error: ${err.message}`),
        ),
      ),
    );
    worker.once('exit', () => finish(() => reject(new ExcelError('CORRUPT_FILE', 'internal error: the reader stopped without a result'))));
  });
}

/** Writes an xlsx workbook. Strings are written as text (never as formulas). */
export function writeXlsx(sheets: SheetSpec[]): Uint8Array {
  return writeXlsxWith(load(), sheets);
}
