// The WebAssembly build reads the files saved by Microsoft Excel and Google Sheets
// exactly like the native Rust build: compares against the golden results.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { lib, fixture, fixturesDir } from './helpers.mjs';

const { readSheet } = lib;

/** Golden JSON → values as the Node API returns them. */
const revive = (rows) => rows.map((r) => r.map((v) => (v !== null && typeof v === 'object' ? new Date(v.d) : v)));

const check = (folder, atLeast) => {
  const dir = `${fixturesDir}/${folder}`;
  const files = readdirSync(dir).filter((f) => /\.(xlsx|xls|xlsb|ods|csv)$/.test(f));
  assert.ok(files.length >= atLeast);
  for (const file of files) {
    const golden = JSON.parse(readFileSync(`${dir}/${file}.json`, 'utf8'));
    const bytes = fixture(`${folder}/${file}`);
    golden.sheetNames.forEach((name, i) => {
      const want = golden.sheets[name];
      if (want.error) {
        assert.throws(() => readSheet(bytes, { sheet: i }), { code: want.error.replace(/([a-z])([A-Z])/g, '$1_$2').toUpperCase() });
        return;
      }
      const res = readSheet(bytes, { sheet: i });
      assert.deepEqual(res.sheetNames, golden.sheetNames, file);
      assert.deepEqual(res.rows, revive(want), `${file} / ${name}`);
    });
  }
};

test('files saved by Excel match the golden results', () => check('excel', 10));
test('files from Google Sheets match the golden results', () => check('google', 4));
