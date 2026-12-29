// Loads the Rust decision module. Production ships enedi_platform.wasm next to
// the function entry. Tests also look at the local release build.
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));

function wasmPath() {
  const candidates = [
    process.env.ENEDI_PLATFORM_WASM,
    join(here, 'enedi_platform.wasm'),
    join(here, 'dist', 'enedi_platform.wasm'),
    join(here, '../../services/target/wasm32-unknown-unknown/release/enedi_platform.wasm'),
  ].filter(Boolean);
  const found = candidates.find((path) => existsSync(path));
  if (!found) {
    throw new Error(
      'enedi_platform.wasm is missing. From the repository root run platform/services/build-wasm.sh.',
    );
  }
  return found;
}

const imports = {
  enedi: {
    enedi_now_ms: () => BigInt(Date.now()),
  },
  __wbindgen_externref_xform__: {
    __wbindgen_externref_statics_end: () => 0,
    __wbindgen_externref_table_set_null: () => {},
    __wbindgen_externref_table_grow: () => 0,
  },
  __wbindgen_placeholder__: {
    __wbindgen_describe: () => {},
  },
};

let exportsPromise;

export async function loadRust() {
  if (!exportsPromise) {
    exportsPromise = WebAssembly.instantiate(readFileSync(wasmPath()), imports).then(
      ({ instance }) => instance.exports,
    );
  }
  return exportsPromise;
}

function place(exp, bytes) {
  const ptr = exp.enedi_alloc(bytes.length);
  new Uint8Array(exp.memory.buffer, ptr, bytes.length).set(bytes);
  return ptr;
}

// `bytes` is the uploaded package `input` is about. Rust reads it in place, so a
// package near the size limit fits in the memory Neon gives a function.
function invoke(exp, op, input, bytes) {
  const req = new TextEncoder().encode(JSON.stringify({ op, input: input ?? {} }));
  const ptr = place(exp, req);
  const pkg = bytes ? place(exp, bytes) : 0;
  const outLen = exp.enedi_call(ptr, req.length, pkg, bytes?.length ?? 0);
  const outPtr = exp.enedi_result_ptr();
  const text = new TextDecoder().decode(new Uint8Array(exp.memory.buffer, outPtr, outLen));
  exp.enedi_dealloc(ptr, req.length);
  if (pkg) exp.enedi_dealloc(pkg, bytes.length);
  return JSON.parse(text);
}

export async function rustCall(op, input, bytes) {
  const exp = await loadRust();
  const result = invoke(exp, op, input, bytes);
  if (!result.ok) {
    const err = new Error(result.error || result.rejected || 'Rust decision failed.');
    err.status = result.status;
    err.reason = result.reason;
    err.rejected = Boolean(result.rejected);
    throw err;
  }
  return result.value;
}

export function b64(bytes) {
  return Buffer.from(bytes).toString('base64');
}
