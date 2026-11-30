// Builds the Rust crate for wasm32 and generates the bindings:
//   wasm/node  CommonJS, loads the binary synchronously (Node.js entry)
//   wasm/web   ES module, fetches the binary on init (browser entry)
import { execFileSync } from 'node:child_process';
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, stdio: 'inherit' });
const require = createRequire(import.meta.url);
const binaryen = require.resolve('binaryen/package.json');
const wasmOpt = path.join(path.dirname(binaryen), require(binaryen).bin['wasm-opt']);
const FEATURES = ['--enable-simd', '--enable-bulk-memory', '--enable-nontrapping-float-to-int', '--enable-sign-ext', '--enable-mutable-globals'];

run('cargo', ['build', '-p', 'excel-rs-wasm', '--release', '--locked', '--target', 'wasm32-unknown-unknown']);
for (const [target, dir] of [['nodejs', 'node'], ['web', 'web']]) {
  run('wasm-bindgen', [
    'target/wasm32-unknown-unknown/release/excel_rs_wasm.wasm',
    '--target', target,
    '--out-dir', `npm/wasm/${dir}`,
    '--experimental-reset-state-function',
  ]);
}
// wasm-opt: about 16 % smaller and a few percent faster. The features match the
// target features in .cargo/config.toml. Run through node: the bin is a script,
// which execFile cannot start on Windows. Both bindings carry the same binary,
// so it is optimised once.
const [node, web] = ['node', 'web'].map((dir) => path.join(root, `npm/wasm/${dir}/excel_rs_wasm_bg.wasm`));
const same = readFileSync(node).equals(readFileSync(web));
run(process.execPath, [wasmOpt, '-O3', ...FEATURES, node, '-o', node]);
if (same) copyFileSync(node, web);
else run(process.execPath, [wasmOpt, '-O3', ...FEATURES, web, '-o', web]);
writeFileSync(path.join(root, 'npm/wasm/web/package.json'), '{ "type": "module" }\n');
