import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { fixture, fixturesDir, lib } from './helpers.mjs';

const detect = await import('../dist/browser/detect.js');
const { detectFormat, readCsvHeader, missingColumns } = detect;
const head = (bytes) => new Uint8Array(bytes.subarray(0, 4096));

test('detects the format from the first bytes of real files', () => {
  const expected = { xlsx: 'xlsx', xlsm: 'xlsx', xlsb: 'xlsx', ods: 'ods', xls: 'xls', csv: 'csv' };
  let checked = 0;
  for (const file of readdirSync(fixturesDir)) {
    const ext = file.split('.').pop();
    if (!(ext in expected)) continue;
    assert.equal(detectFormat(head(fixture(file))), expected[ext], file);
    checked++;
  }
  assert.ok(checked >= 5);
  const written = lib.writeXlsx([{ name: 'S', columns: [], rows: [[1]] }]);
  assert.equal(detectFormat(head(written)), 'xlsx');
});

test('text and binary input', () => {
  const enc = (s) => new TextEncoder().encode(s);
  assert.equal(detectFormat(enc('a;b\n1;2\n')), 'csv');
  assert.equal(detectFormat(new Uint8Array([0xef, 0xbb, 0xbf, 0x61])), 'csv');
  assert.equal(detectFormat(new Uint8Array([0xff, 0xfe, 0x61, 0x00])), 'csv');
  assert.equal(detectFormat(Buffer.from('Müller;Straße\n', 'latin1')), 'csv');
  assert.equal(detectFormat(enc('%PDF-1.7\n')), 'unknown');
  assert.equal(detectFormat(new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0, 1, 2])), 'unknown');
  assert.equal(detectFormat(new Uint8Array()), 'unknown');
});

test('csv header: delimiter, quotes, BOM, line breaks inside quotes', () => {
  assert.deepEqual(readCsvHeader('﻿Name;Menge;"Preis; brutto"\r\n1;2;3'), {
    delimiter: ';',
    columns: ['Name', 'Menge', 'Preis; brutto'],
  });
  assert.deepEqual(readCsvHeader('a,"b ""x""\nc",d\n1,2,3'), { delimiter: ',', columns: ['a', 'b "x"\nc', 'd'] });
  assert.deepEqual(readCsvHeader('a\tb\n'), { delimiter: '\t', columns: ['a', 'b'] });
  assert.deepEqual(readCsvHeader(''), { delimiter: ';', columns: [''] });
});

test('missing required columns, matched like readSheet', () => {
  const schema = {
    a: { header: 'Name', required: true },
    b: { header: 'Menge', aliases: ['Anzahl'], required: true },
    c: { header: 'Preis', required: true },
    d: { header: 'Notiz' },
  };
  assert.deepEqual(missingColumns([' name ', 'ANZAHL'], schema), ['Preis']);
});

test('detect entry stays small and works without WebAssembly', () => {
  const file = fileURLToPath(new URL('../dist/browser/detect.js', import.meta.url));
  const source = readFileSync(file, 'utf8');
  assert.ok(gzipSync(source).length < 2048, `${gzipSync(source).length} bytes gzipped`);
  assert.doesNotMatch(source, /\bimport\b|\.wasm/);
  const cjs = createRequire(import.meta.url)('../dist/node/detect.js');
  assert.equal(cjs.detectFormat(new TextEncoder().encode('a;b')), 'csv');
});

test('markup is not a spreadsheet, UTF-16 without a byte order mark is csv', () => {
  const bytes = (text) => new Uint8Array(Buffer.from(text, 'utf8'));
  assert.equal(detectFormat(bytes('<html><body><table><tr><td>a</td></tr></table></body></html>')), 'unknown');
  assert.equal(detectFormat(bytes('\ufeff<?xml version="1.0"?>\n<?mso-application progid="Excel.Sheet"?>')), 'unknown');
  assert.equal(detectFormat(bytes('<5;Name\n')), 'csv');
  assert.equal(detectFormat(new Uint8Array(Buffer.from('Name;Ort\r\nMüller;Köln\r\n', 'utf16le'))), 'csv');
  assert.equal(detectFormat(new Uint8Array(Buffer.from('Name;Ort\r\n', 'utf16le').swap16())), 'csv');
  assert.equal(detectFormat(new Uint8Array([1, 0, 0, 2, 3, 0, 0, 4])), 'unknown');
  // Characters with a high byte below 32 (dash, quotes, ř) are no control characters.
  for (const text of ['Name;Ort\r\nA – B;„Köln“\r\n', 'Jméno;Město\r\nJiří;Łódź\r\n']) {
    assert.equal(detectFormat(new Uint8Array(Buffer.from(text, 'utf16le'))), 'csv', text);
    assert.deepEqual(lib.readSheet(Buffer.from(text, 'utf16le')).rows.length, 2, text);
  }
});

test('readCsvHeader follows a sep= line', () => {
  assert.deepEqual(readCsvHeader('sep=,\r\nName,Wert;x\r\na,1\r\n'), { delimiter: ',', columns: ['Name', 'Wert;x'] });
  assert.deepEqual(readCsvHeader('\ufeffSEP=;\nName;Wert\n'), { delimiter: ';', columns: ['Name', 'Wert'] });
});
