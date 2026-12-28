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
    if (n) {
        const reply = JSON.parse(decoder.decode(new Uint8Array(engine.memory.buffer, ptr, n)));
        if (channel && message?.type === 'suggest') {
            const active = !!reply.move_info?.tactics;
            const key = [active, meter, enemy].join('/');
            if (key !== previous) {
                // Only presence flags leave this worker, never board or queue data.
                channel.postMessage({active, meter, enemy});
                previous = key;
            }
        }
        postMessage(reply);
    }
}
// The adapter snapshots these options once when loading the two bots.
const settings = globalThis.tmOptions || {};
const channel = settings.channel && typeof BroadcastChannel === 'function'
    ? new BroadcastChannel(settings.channel) : null;
let meter = false, enemy = false, previous;
let period = 500, ponder = false, ready = false, timer;
function thinkUntil(deadline) {
    if (performance.now() >= deadline || !engine.tbp_ponder()) return;
    ready = true;
    timer = setTimeout(() => thinkUntil(deadline), 0);
}
onmessage = ({data}) => {
    const type = data?.type;
    const changed = ['start','play','new_piece','tm_update','rules','stop','quit'].includes(type);
    if (changed) ready = false;
    if ((changed || (settings.style === 'coach' && type === 'suggest')) && timer !== undefined) { clearTimeout(timer); timer = undefined; }
    if (type === 'quit') { channel?.close(); return close(); }
    if (type === 'rules' || type === 'stop') {
        meter = enemy = false;
        previous = undefined;
    }
    if (channel && ['start','play','new_piece','tm_update','suggest'].includes(type)) {
        meter = Number.isInteger(data?.tm_due) || Array.isArray(data?.tm_packets) || Array.isArray(data?.tm_delayed);
        enemy = Array.isArray(data?.tm_enemy?.board);
    }
    if (type === 'start') {
        const ms = settings.period ?? data.tm_period_ms;
        period = Number.isInteger(ms) && ms > 0 && ms <= 180000 ? ms : 500;
        ponder = (settings.ponder ?? data.tm_ponder) === true;
        data = {...data,tm_period_ms:period};
    }
    // A host may ask before the very first timer or include updated telemetry.
    // Use the synchronous strategy in either case, never the previous tree.
    const fresh = type === 'suggest' && ['tm_due','tm_packets','tm_delayed','tm_enemy'].some(k=>k in data);
    if (type === 'suggest' && !data.tm_style) {
        const style = ponder ? ((!ready || fresh) && 'nova') : settings.style;
        if (style) data = {...data,tm_style:style};
    }
    exchange(data);
    // Precompute a root and its graph once per stable preview. A live suggest
    // always re-scores against current telemetry. No unsolicited TBP frames.
    if (settings.style === 'coach' && period >= 120 && ['start','play','new_piece','tm_update'].includes(type)) {
        timer = setTimeout(() => {
            timer = undefined;
            exchange({type:'tm_prepare'});
        }, 0);
    } else if (changed && ponder && !['rules','stop'].includes(type)) {
        const deadline = performance.now() + period * 0.95;
        timer = setTimeout(() => thinkUntil(deadline), 0);
    }
};
exchange();
