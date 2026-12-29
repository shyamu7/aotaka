// Only the coordinator talks to the host. Replicas receive the same public
// TBP updates, including start/resync, and partition the legal first locks.
function spinPool() {
    if (!settings.max || settings.style !== 'spin' || typeof Worker !== 'function'
        || settings.lane || !settings.replica?.startsWith('blob:')) return;
    // Reserve one hardware thread for the site and one for the other bot.
    const count = Math.min(6, (navigator.hardwareConcurrency || 4) - 2);
    if (count < 2) return;
    const workers = [];
    let serial = 0, job;
    // Use suggestion cadence, not the number of play messages: a garbage
    // resync can replace play with start. Never change the seat's PPS.
    let previous, elapsed = 0, intervals = 0, requestMs, penalty = 0;
    function allowance(now, period) {
        const gap = now - previous;
        previous = now;
        if (gap > 2 * period) {
            elapsed = intervals = penalty = 0;
            requestMs = undefined;
        } else if (gap > 0) {
            elapsed += gap;
            if (++intervals === 10) {
                requestMs = Math.round(elapsed/intervals);
                if (requestMs > period * 1.025) penalty = Math.min(250, penalty + 70);
                else if (requestMs <= period * 1.01) penalty = Math.max(0, penalty - 35);
                elapsed = intervals = 0;
            }
        }
        return Math.max(120, Math.min(430,Math.floor(period * .86)) - penalty);
    }
    function reset() {
        if (job) clearTimeout(job.timer);
        job = undefined;
    }
    function finish() {
        if (!job) return;
        const {base, began, rounds, budget} = job;
        reset();
        let result = base, completed = 0;
        // Compare only fully collected rounds. A slow partition must not
        // silently drop an entire group of first moves.
        for (const [width, entries] of rounds) {
            if (entries.size !== count || width <= completed) continue;
            let best = base;
            for (let i=0; i<count; i++) {
                const reply = entries.get(i);
                if (!reply?.moves?.length) continue;
                const a = reply.move_info, b = best.move_info;
                if (a?.score == null || a.forecast_depth !== b.forecast_depth) continue;
                if (a.depth > b.depth || (a.depth === b.depth && a.score > b.score)) best = reply;
            }
            completed = width;
            result = best;
        }
        Object.assign(result.move_info, {
            workers: completed ? count : 0, lane_width: completed,
            request_ms: requestMs, budget_ms: budget,
            search_ms: Math.round(performance.now()-began)
        });
        postMessage(result);
    }
    function retire() {
        for (const w of workers) w.terminate();
        workers.length = 0;
        finish();
    }
    try {
        for (let i=0; i<count; i++) {
            const worker = new Worker(settings.replica,{name:'tetrisbot-spin-lane'});
            workers.push(worker);
            worker.onerror = retire;
            worker.onmessage = ({data}) => {
                if (!job || data.serial !== job.id) return;
                if (data.done) {
                    if (++job.done === count) finish();
                    return;
                }
                if (!job.rounds.has(data.width)) job.rounds.set(data.width,new Map());
                job.rounds.get(data.width).set(i,data.reply);
            };
        }
    } catch {
        retire();
        return;
    }
    return {
        update(data) {
            reset();
            if (data.type === 'quit') return retire();
            if (data.type === 'stop' || data.type === 'rules') {
                previous = requestMs = undefined;
                elapsed = intervals = penalty = 0;
            }
            for (const w of workers) w.postMessage(data);
        },
        suggest(data, period) {
            if (workers.length !== count || period < 333) return false;
            finish();
            const began = performance.now();
            const budget = allowance(began,period);
            const base = exchange({...data,tm_partition:[0,1,256]},true);
            if (!base?.move_info?.width || base.move_info.score == null) {
                if (base) postMessage(base);
                return true;
            }
            const left = budget - (performance.now()-began);
            if (left < 40) {
                postMessage(base);
                return true;
            }
            job = {id:++serial,base,began,budget,rounds:new Map(),done:0,timer:setTimeout(finish,left)};
            const until = performance.timeOrigin + began + budget;
            workers.forEach((w,i) => w.postMessage({type:'spin_search',serial,until,data,i,count}));
            return true;
        }
    };
}

function searchLane({serial,until,data,i,count}) {
    // Stop between passes. Even if one WASM call runs long, the coordinator
    // can still return the last complete round without blocking the clock.
    let estimate = 0;
    for (const width of [256,512,1024,1536,2048]) {
        const before = performance.now();
        if (performance.timeOrigin + before + estimate >= until) break;
        const reply = exchange({...data,tm_partition:[i,count,width]},true);
        postMessage({serial,width,reply});
        estimate = (performance.now()-before) * (width < 1024 ? 1.7 : 1.2);
    }
    postMessage({serial,done:true});
}
