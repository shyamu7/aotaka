// Only the coordinator talks to the host. Replicas receive the same public
// TBP updates, including start/resync, and partition the legal first locks.
function canPartition() {
    const supported = adaptive || settings.style === 'spin';
    return settings.max && supported && typeof Worker === 'function'
        && !settings.lane && settings.replica?.startsWith('blob:');
}
function rankPartitions(entries,count,base) {
    let best = base;
    for (let i=0; i<count; i++) {
        const reply = entries.get(i);
        if (!reply?.moves?.length) continue;
        if (!best || stronger(reply.move_info,best.move_info)) best = reply;
    }
    return best;
}

// Never fill an unfinished pass with first moves from a different width.
function completeRound(rounds, count, base) {
    let result = base, completed = 0;
    for (const [width, entries] of rounds) {
        if (entries.size !== count || width <= completed) continue;
        const best = rankPartitions(entries,count,base);
        if (!best) continue;
        completed = width;
        if (!result?.move_info.adaptive || best.move_info.depth >= result.move_info.depth) result = best;
    }
    return {best:result,width:completed};
}
function spinPool() {
    if (!canPartition()) return;
    // Reserve one hardware thread for the site and one for the other bot.
    const count = Math.min(6, (navigator.hardwareConcurrency || 4) - 2);
    if (count < 2) return;
    const spinCount = adaptive && count >= 3 ? Math.floor(count / 2) : 0;
    const mainCount = count - spinCount;
    const workers = [];
    let serial = 0, job;
    // Use suggestion cadence, not the number of play messages: a garbage
    // resync can replace play with start. Never change the seat's PPS.
    const clock = searchClock();
    function reset() {
        if (job) clearTimeout(job.timer);
        job = undefined;
    }
    function finish() {
        if (!job) return;
        const {base, began, rounds, budget, spinRounds, request} = job;
        reset();
        const primary = completeRound(rounds,mainCount,base);
        const attack = completeRound(spinRounds,spinCount,null);
        const result = arbitrate(primary.best,attack.best,request);
        const completed = (primary.width ? mainCount : 0) + (attack.width ? spinCount : 0);
        Object.assign(result.move_info, {
            workers: completed, lane_width: primary.width,
            ...(spinCount ? {spin_width:attack.width,spin_workers:attack.width ? spinCount : 0} : {}),
            request_ms: clock.interval(), budget_ms: budget,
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
            const worker = new Worker(settings.replica,{name:'aotaka-spin-lane'});
            workers.push(worker);
            worker.onerror = retire;
            if (adaptive && i < mainCount) worker.postMessage({type:'adaptive_init',i,count:mainCount});
            worker.onmessage = ({data}) => {
                if (!job || data.serial !== job.id) return;
                if (data.done) {
                    if (++job.done === count) finish();
                    return;
                }
                const rounds = i < mainCount ? job.rounds : job.spinRounds;
                if (!rounds.has(data.width)) rounds.set(data.width,new Map());
                rounds.get(data.width).set(i < mainCount ? i : i-mainCount,data.reply);
            };
        }
    } catch {
        retire();
        return;
    }
    return {
        update(data) {
            // The guest consumes one reply slot even when it discards
            // the old board. Never let a late lane fill the next slot.
            if (settings.guest && ['start','stop'].includes(data.type)) finish();
            else reset();
            if (data.type === 'quit') return retire();
            if (data.type === 'stop' || data.type === 'rules') {
                clock.restart();
            }
            for (const w of workers) w.postMessage(data);
        },
        suggest(data, period) {
            if (workers.length !== count || period < 333) return false;
            finish();
            const began = performance.now();
            const budget = clock.allowance(began,period);
            const until = performance.timeOrigin + began + budget;
            ++serial;
            if (adaptive) {
                workers.forEach((worker,i) => worker.postMessage(i < mainCount
                    ? {type:'adaptive_search',serial,until,data}
                    : {type:'spin_search',serial,until,i:i-mainCount,count:spinCount,
                        data:{...data,tm_style:'spin',tm_max:true}}));
            }
            const base = adaptive ? adaptiveReply(data,12) : exchange({...data,tm_partition:[0,1,256]},true);
            if (!base?.move_info?.width || base.move_info.score == null) {
                if (base) postMessage(base);
                return true;
            }
            const left = budget - (performance.now()-began);
            if (left < 40) {
                postMessage(base);
                return true;
            }
            job = {id:serial,base,began,budget,rounds:new Map(),spinRounds:new Map(),request:data,done:0,timer:setTimeout(finish,left)};
            if (!adaptive) workers.forEach((w,i) => w.postMessage({type:'spin_search',serial,until,data,i,count}));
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
        if (reply?.move_info?.width === 0) break;
        estimate = (performance.now()-before) * (width < 1024 ? 1.7 : 1.2);
    }
    postMessage({serial,done:true});
}


function searchClock() {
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
                adjust(period);
            }
        }
        return Math.max(120, Math.min(430,Math.floor(period * .86)) - penalty);
    }
    function adjust(period) {
        requestMs = Math.round(elapsed/intervals);
        if (requestMs > period * 1.025) penalty = Math.min(250, penalty + 70);
        else if (requestMs <= period * 1.01) penalty = Math.max(0, penalty - 35);
        elapsed = intervals = 0;
    }
    function restart() {
        previous = requestMs = undefined;
        elapsed = intervals = penalty = 0;
    }
    return {allowance, restart, interval:()=>requestMs};
}
