/**
 * Worker thread of `readSheetAsync`: reads one sheet in its own WebAssembly
 * instance and posts the result as JSON text. The thread ends afterwards, which
 * also releases the WebAssembly memory.
 */
import { parentPort, workerData } from 'node:worker_threads';
import type { WasmApi } from './common';

/** What the worker posts back: the result, an error from the reader, or a crash. */
export type WorkerReply = { json: string } | { error: string } | { trap: string };

const { bytes, options } = workerData as { bytes: Uint8Array; options: string };
let reply: WorkerReply;
try {
  const api = require('../../wasm/node/excel_rs_wasm.js') as WasmApi;
  reply = { json: api.readSheet(bytes, options) };
} catch (err) {
  reply = typeof err === 'string' ? { error: err } : { trap: err instanceof Error ? err.message : String(err) };
}
parentPort!.postMessage(reply);
