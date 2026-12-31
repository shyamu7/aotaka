// Standalone local TBP worker. No network, storage, or host game globals.
'use strict';
const binary = Uint8Array.from(atob('__AOTAKA_WASM__'), c => c.charCodeAt(0));
const engine = new WebAssembly.Instance(new WebAssembly.Module(binary)).exports;
const capacity = engine.tbp_capacity();
const encoder = new TextEncoder(), decoder = new TextDecoder();
function exchange(message, capture=false, dispatchMessage=engine.tbp_dispatch) {
    const bytes = message === undefined ? null : encoder.encode(JSON.stringify(message));
    if (bytes && bytes.length > capacity) {
        if (dispatchMessage === engine.tbp_review) return;
        throw new Error('TBP message exceeds buffer');
    }
    const ptr = engine.tbp_ptr();
    if (bytes) new Uint8Array(engine.memory.buffer, ptr, bytes.length).set(bytes);
    // Only the opt-in browser coordinator adds wall-clock diagnostics.
    // Plain TBP requests keep the same reply as the native engine.
    const began = settings.max && message?.tm_max ? performance.now() : null;
    const n = dispatchMessage(bytes?.length ?? 0);
    if (n < 0) throw new Error('Invalid TBP message');
    if (n) {
        const reply = JSON.parse(decoder.decode(new Uint8Array(engine.memory.buffer, ptr, n)));
        if (began !== null && reply.move_info?.width != null)
            reply.move_info.search_ms = Math.round(performance.now()-began);
        if (capture) return reply;
        if (channel && message?.type === 'suggest') reportPresence(reply.move_info);
        postMessage(reply);
    }
}
function reportPresence(info) {
    const active = !!(info?.tactics || info?.spin);
    const key = [active, meter, enemy].join('/');
    if (key === previous) return;
    // Only presence flags leave this worker, never board or queue data.
    channel.postMessage({active, meter, enemy});
    previous = key;
}
// The adapter snapshots these options once when loading the two bots.
const configured = __CONFIGURED__;
const supplied = globalThis.tmOptions || {};
// Only transport settings can reach a Worker with a frozen policy.
const settings = configured
    ? {period:supplied.period, intervalNs:supplied.intervalNs, ponder:false}
    : supplied;
const channel = settings.channel && typeof BroadcastChannel === 'function'
    ? new BroadcastChannel(settings.channel) : null;
__ADAPTIVE__
__SPIN_POOL__
const pool = spinPool();
let meter = false, enemy = false, previous;
let period = 500, ponder = false, ready = false, timer;
function thinkUntil(deadline) {
    if (performance.now() >= deadline || !engine.tbp_ponder()) return;
    ready = true;
    timer = setTimeout(() => thinkUntil(deadline), 0);
}
function clockStart(data) {
    if (data.type === 'start') {
        const ms = settings.period ?? data.tm_period_ms;
        period = Number.isInteger(ms) && ms > 0 && ms <= 180000 ? ms : 500;
        ponder = (settings.ponder ?? data.tm_ponder) === true;
        data = {...data,tm_period_ms:period};
        const ns = settings.intervalNs ?? data.tm_interval_ns;
        if (Number.isInteger(ns) && ns >= 1e6 && ns <= 180000e6 && Math.round(ns/1e6) === period) {
            period = ns / 1e6;
            if (settings.intervalNs !== undefined && (!adaptive || data.tm_lock_index != null)) {
                data.tm_interval_ns = ns;
                data.tm_lock_index ??= 1;
            }
        }
    }
    return data;
}
onmessage = ({data}) => {
    if (adaptive && handleAdaptive(data)) return;
    if (adaptive && !settings.lane) data = adaptiveState(data);
    dispatch(data);
};
function dispatch(data) {
    const type = data?.type;
    if (type === 'spin_search' && settings.lane) return searchLane(data);
    const changed = ['start','play','new_piece','tm_preview','tm_update','rules','stop','quit'].includes(type);
    if (changed) ready = false;
    if ((changed || (settings.style === 'coach' && type === 'suggest')) && timer !== undefined) { clearTimeout(timer); timer = undefined; }
    if (type === 'quit') { pool?.update(data); channel?.close(); return close(); }
    updateChannel(type,data);
    data = clockStart(data);
    if (changed) pool?.update(data);
    requestMove(type,data);
    schedulePonder(type,changed);
}
function updateChannel(type,data) {
    if (type === 'rules' || type === 'stop') {
        meter = enemy = false;
        previous = undefined;
    }
    if (channel && ['start','play','new_piece','tm_preview','tm_update','suggest'].includes(type)) {
        meter = Number.isInteger(data?.tm_due) || Array.isArray(data?.tm_packets) || Array.isArray(data?.tm_delayed);
        enemy = Array.isArray(data?.tm_enemy?.board);
    }
}
function requestMove(type,data) {
    // A host may ask before the very first timer or include updated telemetry.
    // Use the synchronous strategy in either case, never the previous tree.
    const fresh = type === 'suggest' && ['tm_due','tm_packets','tm_delayed','tm_enemy'].some(k=>k in data);
    if (!configured && type === 'suggest' && !data.tm_style) {
        const style = ponder ? ((!ready || fresh) && 'nova') : settings.style;
        if (style) data = {...data,tm_style:style};
    }
    if (settings.max && type === 'suggest' && data.tm_style === 'spin') {
        if (requestSpin(data)) return;
    }
    exchange(data);
}
function requestSpin(data) {
    if (['tm_request_id','tm_revision','tm_route'].some(k=>k in data)) return false;
    const max = {...data,tm_max:true};
    if (!pool?.suggest(max,period)) exchange(max);
    return true;
}
function schedulePonder(type,changed) {
    // Precompute a root and its graph once per stable preview. A live suggest
    // always re-scores against current telemetry. No unsolicited TBP frames.
    if (settings.style === 'coach' && period >= 120 && ['start','play','new_piece','tm_preview','tm_update'].includes(type)) {
        timer = setTimeout(() => {
            timer = undefined;
            exchange({type:'tm_prepare'});
        }, 0);
    } else if (changed && ponder && !['rules','stop'].includes(type)) {
        const deadline = performance.now() + period * 0.95;
        timer = setTimeout(() => thinkUntil(deadline), 0);
    }
}
exchange();
