/**
 * Worker thread of `readSheetAsync`: reads one sheet in its own WebAssembly
 * instance and posts the result as JSON text, the rows in chunks. The thread ends afterwards, which
 * also releases the WebAssembly memory.
 */
import { parentPort, workerData } from 'node:worker_threads';
import type { WasmApi } from './common';

/** What the worker posts back: the result, an error from the reader, or a crash. */
export type WorkerReply = { head: string; chunks: string[] } | { error: string } | { trap: string };

const { bytes, options } = workerData as { bytes: Uint8Array; options: string };
let reply: WorkerReply;
try {
  const api = require('../../wasm/node/excel_rs_wasm.js') as WasmApi;
  // Sent in one message: single ones would pile up while the main thread parses.
  const chunks: string[] = [];
  reply = { head: api.readSheet(bytes, options, { rows: (json) => chunks.push(json) }), chunks };
} catch (err) {
  reply = typeof err === 'string' ? { error: err } : { trap: err instanceof Error ? err.message : String(err) };
}
parentPort!.postMessage(reply);
