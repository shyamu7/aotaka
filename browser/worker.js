// Standalone local TBP worker. No network, storage, or host game globals.
'use strict';
const binary = Uint8Array.from(atob('__TETRISBOT_WASM__'), c => c.charCodeAt(0));
const engine = new WebAssembly.Instance(new WebAssembly.Module(binary)).exports;
const capacity = engine.tbp_capacity();
const encoder = new TextEncoder(), decoder = new TextDecoder();
function exchange(message) {
    const bytes = message === undefined ? null : encoder.encode(JSON.stringify(message));
    if (bytes && bytes.length > capacity) throw new Error('TBP message exceeds buffer');
    const ptr = engine.tbp_ptr();
    if (bytes) new Uint8Array(engine.memory.buffer, ptr, bytes.length).set(bytes);
    const n = engine.tbp_dispatch(bytes?.length ?? 0);
    if (n < 0) throw new Error('Invalid TBP message');
    if (n) postMessage(JSON.parse(decoder.decode(new Uint8Array(engine.memory.buffer, ptr, n))));
}
onmessage = ({data}) => {
    if (data?.type === 'quit') return close();
    exchange(data);
};
exchange();
