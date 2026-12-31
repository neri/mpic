// Run from the repository root. Optional MPIC files exercise both decoders.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync } from 'node:fs';
import { brotliCompressSync, gzipSync } from 'node:zlib';

const target = 'wasm32-unknown-unknown';
const dir = 'target/wasm-size';
mkdirSync(dir, { recursive: true });

function build(v2) {
    const name = v2 ? 'v2' : 'v1';
    execFileSync('cargo', [
        'build', '--release', '--target', target, '--example', 'wasm_decoder',
        '--no-default-features', ...(v2 ? ['--features', 'v2'] : []),
        '--target-dir', dir,
    ], {
        stdio: 'inherit',
        env: {
            ...process.env,
            CARGO_PROFILE_RELEASE_OPT_LEVEL: 'z',
            CARGO_PROFILE_RELEASE_LTO: 'fat',
            CARGO_PROFILE_RELEASE_CODEGEN_UNITS: '1',
            CARGO_PROFILE_RELEASE_PANIC: 'abort',
            CARGO_PROFILE_RELEASE_STRIP: 'symbols',
        },
    });
    const file = `${dir}/${name}.wasm`;
    copyFileSync(`${dir}/${target}/release/examples/wasm_decoder.wasm`, file);
    const bytes = readFileSync(file);
    const module = new WebAssembly.Module(bytes);
    assert.deepEqual(WebAssembly.Module.imports(module), []);
    const sizes = {
        wasm: bytes.length,
        gzip: gzipSync(bytes, { level: 9 }).length,
        brotli: brotliCompressSync(bytes).length,
    };
    return { module, sizes };
}

function decode(module, data) {
    const { memory, decode } = new WebAssembly.Instance(module).exports;
    const size = data.readUInt16LE(4) * data.readUInt16LE(6) * 3;
    assert(data.length + size < 2 ** 31);
    const page = 65536;
    const input = memory.grow(Math.ceil((data.length + size) / page)) * page;
    new Uint8Array(memory.buffer, input, data.length).set(data);
    const output = input + data.length;
    if (!decode(input, data.length, output, size)) return null;
    return Buffer.from(memory.buffer, output, size);
}

const v1 = build(false);
const v2 = build(true);
const delta = {};
for (const key of Object.keys(v1.sizes)) delta[key] = v2.sizes[key] - v1.sizes[key];
console.table({ 'V0/V1': v1.sizes, 'V0/V1/V2': v2.sizes, 'Added bytes': delta });

for (const file of process.argv.slice(2)) {
    const data = readFileSync(file);
    const pixels = decode(v2.module, data);
    assert(pixels, file);
    const legacy = decode(v1.module, data);
    if (data[8] === 2) assert.equal(legacy, null);
    else assert.deepEqual(legacy, pixels);
    console.log(`${file} (V${data[8]}): OK`);
}
