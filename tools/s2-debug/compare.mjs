// Only the offline example exports this API. No live worker or upstream data.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const [, , binary, wasm] = process.argv;
const native = execFileSync(binary, { encoding: "utf8" }).trimEnd();
const module = new WebAssembly.Module(readFileSync(wasm));
assert.deepEqual(WebAssembly.Module.imports(module), []);
const api = new WebAssembly.Instance(module).exports;
const start = api.parity_ptr();
const size = api.parity_len();
const bytes = new Uint8Array(api.memory.buffer, start, size);
const encoded = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
const report = JSON.parse(encoded);
assert.deepEqual(report, JSON.parse(native));
// Preserve exact i64 scores even outside the safe integer range of Number.
assert.equal(encoded, native);
assert.equal(report.cases.length, 8);
let paths = 0;
for (const entry of report.cases) {
  assert.ok(entry.expanded > 0 && entry.alternatives[entry.selected]);
  paths += entry.alternatives.length;
}
console.log(`Aotaka S2 native/WASM match: ${report.cases.length} cases, ${paths} ranked paths replayed per target`);
