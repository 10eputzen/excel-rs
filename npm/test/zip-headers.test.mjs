import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fixture, lib, plain } from './helpers.mjs';

/** Changes the time in every central directory entry, as if the clock had ticked between the two headers. */
function withClockTick(bytes) {
  const out = Buffer.from(bytes);
  let at = out.indexOf('PK\x01\x02', 'latin1');
  let entries = 0;
  while (out.readUInt32LE(at) === 0x02014b50) {
    out[at + 12] ^= 1;
    at += 46 + out.readUInt16LE(at + 28) + out.readUInt16LE(at + 30) + out.readUInt16LE(at + 32);
    entries++;
  }
  assert.ok(entries > 0);
  return out;
}

test('reads workbooks whose zip headers differ in the modification time', () => {
  for (const name of ['reference-libreoffice.xlsx', 'reference-libreoffice.ods', 'reference-sheetjs.xlsb']) {
    const original = fixture(name);
    assert.deepEqual(plain(lib.readSheet(withClockTick(original)).rows), plain(lib.readSheet(original).rows), name);
  }
});
