// Only an explicitly selected, built-in strategy can bind the extra profile.
// Frozen configurations never go through this path.
const adaptive = settings.style === 'adaptive_max';
if (adaptive && !settings.lane && !engine.tbp_adaptive(0,1))
    throw new Error('Adaptive strategy unavailable');

function handleAdaptive(data) {
    if (settings.lane && data.type === 'adaptive_init') {
        if (!engine.tbp_adaptive(data.i,data.count)) throw new Error('Invalid adaptive replica');
        return true;
    }
    if (settings.lane && data.type === 'adaptive_search') {
        adaptiveLane(data);
        return true;
    }
    if (data.type !== 'suggest') return false;
    const guarded = ['tm_request_id','tm_revision','tm_route'].some(k=>k in data);
    if (guarded || !pool?.suggest(data,period)) {
        const reply = adaptiveReply(data,12);
        if (reply) postMessage(reply);
    }
    return true;
}

function adaptiveReply(data, width) {
    const start = performance.now();
    const reply = exchange(data,true);
    const info = reply?.move_info;
    if (!info?.decision?.adaptive) return reply;
    const row = info.decision.adaptive.rows.find(r=>r.selected);
    Object.assign(info, {adaptive:true, width, score:row?.total,
        plan:row?.kind, search_ms:Math.round(performance.now()-start)});
    return reply;
}

function stronger(a,b) {
    if (a?.score == null || a.forecast_depth !== b.forecast_depth) return false;
    if (b.adaptive) return strongerPlan(a,b);
    return a.depth > b.depth || (a.depth === b.depth && a.score > b.score);
}

function strongerPlan(a,b) {
    if (!a.adaptive || a.fallback || a.truncated) return false;
    // Match the native publisher. A beam that ran out of survivors after
    // one lock cannot veto a longer legal line by its lower short-term risk.
    if (a.depth !== b.depth) return a.depth > b.depth;
    const x = a.decision.chosen, y = b.decision.chosen;
    // Mirror the configured center guard before comparing route scores.
    if ((x.center > 20) !== (y.center > 20)) return x.center <= 20;
    if (x.center > 20 && x.sent !== y.sent) return x.sent > y.sent;
    if (a.safety !== b.safety) return a.safety < b.safety;
    if (x.center > 20 && x.center !== y.center) return x.center < y.center;
    return a.score > b.score;
}

function adaptiveLane({serial,until,data}) {
    let estimate = 0;
    for (const width of [48,128,256]) {
        const before = performance.now();
        if (performance.timeOrigin + before + estimate >= until) break;
        if (!engine.tbp_widen(width)) throw new Error('Unbound adaptive lane');
        const reply = adaptiveReply(data,width);
        if (!reply?.move_info?.adaptive) break;
        postMessage({serial,width,reply});
        // Keep time for the coordinator. A late pass cannot delay publication.
        estimate = (performance.now()-before) * (width === 48 ? 2.7 : 2.1);
    }
    postMessage({serial,done:true});
}

// A first empty seven-bag start permits inference. A resync or a
// contradictory preview does not establish a new bag boundary.
let firstStart = true, sevenBag = false;
function adaptiveState(data) {
    if (data.type === 'rules') {
        sevenBag = data.randomizer === 'seven_bag';
        firstStart = true;
    }
    if (data.type !== 'start') return data;
    const opening = firstStart;
    firstStart = false;
    if (!opening || data.hold != null || data.board?.some(r=>r.some(Boolean))) return data;
    if (settings.intervalNs) data = {...data,tm_lock_index:data.tm_lock_index ?? 1};
    if (!sevenBag || data.randomizer || (data.tm_lock_index ?? 1) !== 1 ||
        data.queue?.length !== 6 || new Set(data.queue).size !== 6) return data;
    const left = [...'IJLOSTZ'].filter(p=>!data.queue.includes(p));
    if (left.length !== 1) return data;
    return {...data,randomizer:{type:'seven_bag',bag_state:left}};
}

// Each expert ranks its own partitions. Their internal scores have different
// scales, so compare the legal first locks and the adaptive route instead.
function chooseExpert(info, plan, spin) {
    if (!spin) return 'plan';
    if (!plan) return 'spin';
    if (plan.pc || plan.action === spin.action) return 'plan';
    if (spin.pc) return 'spin';
    if (Math.max(plan.danger,spin.danger) >= 15) {
        if (spin.danger >= 15 || spin.rise > plan.rise) return 'plan';
        return 'spin';
    }
    if (plan.rise !== spin.rise) return plan.rise < spin.rise ? 'plan' : 'spin';
    if (plan.cancelled !== spin.cancelled) return plan.cancelled > spin.cancelled ? 'plan' : 'spin';
    return attackExpert(info,plan,spin);
}

function attackExpert(info,plan,spin) {
    if (plan.sent > spin.sent || (plan.dug > spin.dug && !spin.sent)) return 'plan';
    const line = info.campaign?.line || [];
    const conversion = line.slice(0,3).some(e=>e.pc || e.sent>=4 || e.cancelled>=4);
    const building = ['pc','opening'].includes(info.plan) || (info.plan === 'ren' && plan.lines);
    if ((conversion || building) && !spin.sent) return 'plan';
    return 'spin';
}

function arbitrate(plan, spin, request) {
    if (!spin?.moves?.length || !spin.move_info?.spin) return plan;
    const judged = exchange({...request,nominees:[plan.moves[0],spin.moves[0]]},true,engine.tbp_review);
    if (!judged) return plan;
    const info = plan.move_info;
    const selected = chooseExpert(info,judged.plan,judged.spin);
    const result = selected === 'spin' ? spin : plan;
    result.move_info.expert = {selected,mode:info.decision.adaptive.mode,...judged};
    if (selected === 'spin') {
        Object.assign(result.move_info,{adaptive:true,plan:'spin_max',action:judged.spin.action});
    }
    return result;
}
