import { test } from 'node:test';
import assert from 'node:assert/strict';
import { lib, fixture } from './helpers.mjs';

const { readSheet, readSheetAsync, writeXlsx, ExcelError } = lib;

test('readSheetAsync returns what readSheet returns', async () => {
  for (const file of ['reference-libreoffice.xlsx', 'reference-libreoffice.xls', 'reference-libreoffice.ods', 'german-excel.csv']) {
    const bytes = fixture(file);
    assert.deepEqual(await readSheetAsync(bytes), readSheet(bytes), file);
    assert.deepEqual(await readSheetAsync(bytes, { sheet: 0, maxRows: 100 }), readSheet(bytes, { sheet: 0, maxRows: 100 }), file);
  }
});

test('readSheetAsync applies a schema with functions on the calling thread', async () => {
  const bytes = writeXlsx([{ name: 'S', columns: [{ header: 'Name' }, { header: 'Menge' }], rows: [['a', 1], ['b', 'x'], ['c', 3]] }]);
  const schema = {
    name: { header: 'Name', required: true, pattern: /^[a-z]$/ },
    qty: { header: 'Menge', type: 'integer', validate: (n) => (n < 3 ? undefined : 'ist zu groß.') },
  };
  const res = await readSheetAsync(bytes, { schema });
  assert.deepEqual(res, readSheet(bytes, { schema }));
  assert.deepEqual(res.rows, [{ name: 'a', qty: 1 }]);
  assert.deepEqual(res.errors.map((e) => e.code), ['INVALID_TYPE', 'CUSTOM']);
});

test('readSheetAsync rejects with the errors of readSheet', async () => {
  const xlsx = fixture('reference-libreoffice.xlsx');
  await assert.rejects(readSheetAsync(xlsx, { maxRows: 3 }), { name: 'ExcelError', code: 'TOO_LARGE' });
  await assert.rejects(readSheetAsync(xlsx, { sheet: 'nope' }), { code: 'SHEET_NOT_FOUND' });
  await assert.rejects(readSheetAsync(xlsx.subarray(0, 200)), { code: 'CORRUPT_FILE' });
  await assert.rejects(readSheetAsync(xlsx, { maxBytes: 10 }), { code: 'TOO_LARGE' });
  await assert.rejects(readSheetAsync(xlsx, { timeoutMs: -1 }), { code: 'INVALID_INPUT' });
  await assert.rejects(readSheetAsync(xlsx, { timeoutMs: 2 ** 31 }), { code: 'INVALID_INPUT' });
  await assert.rejects(readSheetAsync(xlsx, { schema: {} }), { code: 'INVALID_INPUT' });
  await assert.rejects(readSheetAsync('nope'), (e) => e instanceof ExcelError && e.code === 'INVALID_INPUT');
});

test('readSheetAsync stops a read that takes too long and keeps the event loop free', async () => {
  const rows = Array.from({ length: 100_000 }, (_, i) => [i, `text ${i}`, i * 2]);
  const big = writeXlsx([{ name: 'S', columns: [], rows }]);
  await assert.rejects(readSheetAsync(big, { timeoutMs: 1 }), { code: 'TIMEOUT' });
  // While the worker reads, timers on this thread keep firing.
  let ticks = 0;
  const timer = setInterval(() => ticks++, 5);
  const res = await readSheetAsync(big);
  clearInterval(timer);
  assert.equal(res.rows.length, 100_000);
  assert.ok(ticks >= 3, `only ${ticks} ticks`);
  // The caller's buffer is still usable.
  assert.equal(readSheet(big, { maxRows: 100_000 }).rows.length, 100_000);
});

test('readSheetAsync reads a view of a larger buffer', async () => {
  const xlsx = fixture('reference-libreoffice.xlsx');
  const padded = new Uint8Array(xlsx.length + 2000);
  padded.set(xlsx, 1000);
  assert.deepEqual(await readSheetAsync(padded.subarray(1000, 1000 + xlsx.length)), readSheet(xlsx));
  assert.equal(padded.buffer.byteLength, xlsx.length + 2000);
});

test('#16: a result larger than one chunk keeps every row in order', async () => {
  const rows = Array.from({ length: 30_000 }, (_, i) => [i, `Zeile ${i} mit Text für mehrere Pakete`, new Date(Date.UTC(2024, 0, 1 + (i % 300)))]);
  const file = lib.writeXlsx([{ name: 'S', columns: [], rows }]);
  assert.deepEqual(lib.readSheet(file).rows, rows);
  assert.deepEqual(await lib.readSheetAsync(file), { sheetNames: ['S'], sheet: 'S', rows });
});
