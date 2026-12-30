// ./dev check builds the no-PC fixture. For a stock cold-clear.toml build, pass --book.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const {execFileSync} = require('node:child_process');

const bundle = 'target/browser-configured/';
const receipt = JSON.parse(fs.readFileSync(bundle + 'config.json'));
const source = fs.readFileSync(bundle + 'aotaka.js', 'utf8');
const book = process.argv.includes('--book');
const options = book
    ? ['--bot-config','config/styles/cold-clear.toml']
    : ['--bot-config','config/styles/no-pc.toml','--set','search.depth=2','--set','search.budget_us=0'];
const adaptive = process.argv.includes('--adaptive');
const deep = adaptive || process.argv.includes('--campaign-deep');
const campaign = deep || process.argv.includes('--campaign');
if (campaign) options.splice(0, options.length, '--bot-config',
    adaptive ? 'config/styles/adaptive.toml' : deep ? 'config/styles/campaign-deep.toml' : 'config/styles/campaign.toml');
const bounded = process.argv.includes('--bounded');
if (bounded) options.push('--set','search.initial_width=2','--set','search.max_expansions=3');
const exploration = process.argv.includes('--exploration');
const dag = process.argv.includes('--dag');
if (dag) options.push('--set','exploration.algorithm=dag','--set','exploration.sampling=weighted');
if (exploration) options.push('--set','exploration.algorithm=puct','--set','exploration.simulations=8',
    '--set','exploration.expansions=16','--set','exploration.horizon=3');
const scoring = process.argv.includes('--scoring');
if (scoring) options.push('--set','scoring.covered_depth=-2','--set','scoring.well=[7,7,7,7,7,7,7,7,7,7]');
const strategy = process.argv.includes('--strategy');
if (strategy) options.push('--set','strategy.slot_limit=2','--set','strategy.slot_lines=12',
    '--set','strategy.ren=[1,2,3,4,5]','--set','strategy.book_depth=3');
const decision = process.argv.includes('--decision');
if (decision) options.push('--set','decision.safety=center','--set','decision.book_first=true',
    '--set','decision.gate=10','--set','decision.belief=6');
const engine = 'target/release/aotaka';
const config = JSON.parse(execFileSync(engine,['config','--host','wasm',...options]));
assert.deepEqual(receipt, config);
assert.ok(fs.readFileSync(bundle+'guest.js','utf8').includes(receipt.digest.slice(0,12)));

function compare(...messages) {
    const scenario = [{type:'rules',randomizer:'seven_bag'}, ...messages, {type:'quit'}];
    const expected = execFileSync(engine,['tbp', ...options, '--expect-config',receipt.digest],{
        input:scenario.map(m=>JSON.stringify(m)+'\n').join(''),encoding:'utf8'
    }).trim().split('\n').map(line=>JSON.parse(line));
    const got = [];
    const worker = {
        TextEncoder, TextDecoder, atob, onmessage:null,
        // An old host's settings must not alter the offline build.
        tmOptions:{style:'spin', ponder:true, max:true, replica:'blob:old'},
        postMessage(m) { got.push(JSON.parse(JSON.stringify(m))); },
        setTimeout() { assert.fail('a frozen seat started a legacy background search'); },
        close() {}
    };
    vm.runInNewContext(source,worker);
    for (const data of scenario) worker.onmessage({data:structuredClone(data)});
    // Native reports measured search time. WASM has no monotonic clock.
    for (const reply of expected) {
        const interval = reply.move_info?.interval;
        if (!interval) continue;
        assert.ok(Number.isSafeInteger(interval.elapsed_us) && interval.elapsed_us >= 0);
        if (interval.elapsed_us > 0) assert.ok(Number.isFinite(interval.nps));
        interval.elapsed_us = null;
        interval.nps = null;
    }
    // Cache accounting includes platform-dependent pointer and allocation sizes.
    for (const reply of [...got,...expected]) {
        const details = reply.move_info?.exploration;
        if (!details) continue;
        assert.ok(Number.isSafeInteger(details.resident_bytes) &&
            details.resident_bytes >= 0 && details.resident_bytes <= details.memory_kib * 1024);
        delete details.resident_bytes;
    }
    assert.deepEqual(got, expected);
    assert.equal(got[0].type, 'info');
    assert.equal(got[1].type, 'ready');
    return got.slice(2);
}

const board = Array.from({length:40}, () => Array(10).fill(null));
const start = {type:'start', queue:[...'TIJLOS'], board, combo:0, back_to_back:false, hold:null};
const suggest = {type:'suggest'};
if (campaign) {
    const [choice] = compare(start, suggest);
    const c = choice.move_info.campaign;
    assert.equal(c.first.age,1);
    assert.deepEqual(c.first,c.line[0]);
    if (deep) {
        assert.equal(config.policy.search.depth,6);
        // Empty Hold reserves one preview unless the seventh piece is proven.
        assert.equal(c.line.length,5);
        assert.equal(choice.move_info.resources.pc_parallel,false);
        for (const position of [
            {...start,hold:'Z'},
            {...start,randomizer:{type:'seven_bag',bag_state:['Z']}},
        ]) {
            const [full] = compare(position, suggest);
            assert.equal(full.move_info.campaign.line.length,6);
            assert.equal(full.move_info.resources.pc_parallel,false);
        }
    } else {
        assert.equal(c.line.length,config.policy.search.depth);
    }
    if (adaptive) {
        const [safe] = compare(start, {...suggest, tm_due:18, tm_delayed:[]});
        const info = safe.move_info.decision;
        assert.equal(info.adaptive.mode,'survival');
        assert.equal(info.adaptive.enemy,null);
        const chosen = info.adaptive.rows.filter(row=>row.selected);
        assert.equal(chosen.length,1);
        assert.equal(chosen[0].rank,info.rank);
        assert.equal(chosen[0].root,info.chosen.root);
        assert.equal(chosen[0].due,18);
        assert.equal(chosen[0].scouting,0);
        console.log('Adaptive Worker agrees on survival, chosen input and hidden enemy.');
    }
    assert.ok(c.alternatives.length <= config.policy.strategy.campaign.reserve);
    const updates = Array.from({length:choice.moves[0].location.type === 'T' ? 1 : 2},
        (_, i) => ({type:'new_piece',piece:['Z','I'][i]}));
    const [next] = compare(start, {type:'play',move:choice.moves[0]}, ...updates, suggest);
    const [,resumed] = compare(start, suggest, {type:'play',move:choice.moves[0]}, ...updates, suggest);
    assert.equal(next.move_info.campaign.resumed,false);
    assert.equal(resumed.move_info.campaign.resumed,true);
    const [late] = compare({...start,queue:[...'TIJLO'],randomizer:{type:'seven_bag',bag_state:['S','Z']}},
        {type:'tm_prepare_preview',tm_revision:2,min_depth:1});
    assert.equal(late.detail.prepared,2);
    console.log('Campaign Worker agrees on plans, confirmation, alternatives and late previews.');
    process.exit(0);
}
if (book) {
    const opening = {...start,queue:[...'SLTZJO']};
    const known = {...opening,randomizer:{type:'seven_bag',bag_state:['I']}};
    assert.equal(compare(known, suggest)[0].move_info.opening, 'cc-mko');
    assert.equal(compare(opening, suggest)[0].move_info.opening_proposal, null);
}
for (const locks of (book ? [1,2,3] : [1,2])) {
    // The two-lock route uses Hold and clears a double before the last O.
    const well = board.map((row,y) => y < 4 ? [...row].fill('G',0,10-locks) : row);
    const state = {...start, board:well, hold:locks === 1 ? null : 'O', queue:[...'IOJSTZ'],
        tm_interval_ns:500000000,tm_period_ms:500,tm_lock_index:11};
    const info = compare(state, {...suggest,tm_due:0,tm_delayed:[]})[0].move_info;
    if (book) {
        assert.equal(info.pc_hint.source, 'pcf');
        assert.equal(info.pc_hint.locks, locks);
        assert.equal(info.pc_route, locks);
        if (locks < 3) assert.equal(info.pc_hint.selected, true);
    } else {
        assert.equal(info.pc_hint, null);
        assert.equal(info.pc_route, 0);
    }
    if (locks === 1) assert.equal(info.projection.raw, 10);
}
const [first, style, policy, second, fresh] = compare(start, suggest,
    {...suggest,tm_style:'nova'}, {...suggest,tm_policy:{tactics:{pc:'force'}}},
    {type:'stop'}, {...start,queue:[...'IJLOTS']}, suggest,
    {...start,tm_interval_ns:500000000,tm_period_ms:500,tm_lock_index:1}, suggest);
// An empty board after a resync could be a PC continuation. Only the
// initial start or an explicit first lock identifies the opening phase.
assert.equal(second.move_info.pc_phase, 'unknown');
assert.equal(second.move_info.pc_enabled, false);
for (const response of [first,second,fresh]) {
    assert.equal(response.moves.length,1);
    assert.equal(response.move_info.depth,config.policy.search.depth);
}
for (const response of [first,fresh]) {
    assert.equal(response.move_info.pc_phase, 'opening');
    assert.equal(response.move_info.pc_enabled,book);
}
for (const response of [style,policy]) {
    assert.deepEqual(response.moves, []);
    assert.match(response.move_info.error, /宿主/);
}
console.log('Configured Worker and native TBP agree on resources, restarts and rejection paths.');

const [unknown, zero, enemyUpdate, incoming] = compare(start, suggest,
    {type:'tm_update',tm_due:0,tm_delayed:[]}, suggest,
    {type:'tm_update',tm_enemy:start}, suggest,
    {type:'tm_update',tm_due:2,tm_delayed:[[3,200]]}, suggest);
for (const reply of [unknown,zero,enemyUpdate,incoming]) {
    const {turn,action} = reply.move_info;
    assert.equal(turn.ply, 1);
    assert.equal(turn.command, action);
    assert.equal(turn.binding.backend, 'jstris_beam');
    assert.equal(turn.position.visible, 'TIJLOS');
}
assert.equal(unknown.move_info.turn.incoming, null);
assert.equal(zero.move_info.turn.incoming, 0);
assert.equal(enemyUpdate.move_info.turn.incoming, null);
assert.equal(incoming.move_info.turn.incoming, 5);

const [newTurn, repeat, changed, repeatedMeter, cleared] = compare(start, suggest, suggest,
    {...suggest,tm_due:2,tm_delayed:[]}, {...suggest,tm_due:2,tm_delayed:[]},
    {type:'tm_update',tm_due:2,tm_delayed:[]}, suggest);
assert.deepEqual(newTurn,repeat);
assert.deepEqual(changed,repeatedMeter);
assert.equal(newTurn.move_info.interval.samples, 1);
assert.equal(changed.move_info.interval.samples, 2);
assert.equal(changed.move_info.interval.cache_hits, 1);
assert.equal(newTurn.move_info.plan.steps.length, newTurn.move_info.depth);
assert.equal(changed.move_info.turn.incoming,2);
assert.equal(cleared.move_info.turn.incoming,2);
if (decision) {
    const info = newTurn.move_info;
    assert.deepEqual(info.turn.binding.decision, config.policy.decision);
    assert.equal(info.decision.model.attack_posterior, null);
    assert.equal(enemyUpdate.move_info.decision.model.theirs, null);
    assert.equal(changed.move_info.decision.incoming, 2);
    assert.equal(incoming.move_info.decision.incoming, 2);
    assert.ok(changed.move_info.decision.candidates > 0);
}
if (strategy) {
    const info = newTurn.move_info;
    assert.deepEqual(info.turn.binding.strategy, config.policy.strategy);
    assert.ok(info.strategy.last.fills >= 0);
    assert.equal(info.strategy.pc,null);
}
if (scoring) {
    const info = newTurn.move_info;
    assert.equal(info.evaluation.delta.well,7);
    assert.equal(info.evaluation.score,info.evaluation.position+info.evaluation.reward);
    assert.deepEqual(info.turn.binding.scoring, config.policy.scoring);
}
if (dag) {
    const info = newTurn.move_info.exploration;
    assert.equal(info.algorithm,'dag');
    assert.equal(info.sampling,'weighted');
    assert.ok(info.dag.backups > 0 && info.dag.draws > 0);
    assert.equal(info.dag.owners,1);
    assert.equal(info.dag.expanded,info.dag.shared+info.dag.exclusive+1);
}
if (exploration) {
    const info = newTurn.move_info;
    assert.equal(info.exploration.algorithm, 'puct');
    assert.equal(info.exploration.simulations, 8);
    assert.equal(info.exploration.expansions, info.work.exploration_expansions);
    assert.equal(info.interval.unit, 'search_parents');
}
if (bounded) {
    const w = newTurn.move_info.work;
    assert.equal(w.max_expansions,3);
    assert.equal(w.expansions,3);
    assert.equal(w.width,2);
    assert.equal(w.stop,'max_expansions');
    assert.equal(newTurn.move_info.turn.expired,false);
}

const [partial, prep, append, hit, stale] = compare(
    {...start,queue:[...'TIJLO'],randomizer:{type:'seven_bag',bag_state:['S','Z']}},
    {...suggest,tm_partial:true}, {type:'tm_prepare_preview',tm_revision:2,min_depth:1},
    {type:'tm_preview',tm_revision:2,pieces:['S']},
    {...suggest,tm_revision:3,tm_request_id:42,tm_route:'segments'},
    {type:'tm_preview',tm_revision:2,pieces:['Z']});
assert.equal(partial.move_info.reason,'short_preview_reserve');
assert.equal(prep.detail.possible,2);
assert.equal(append.tm_revision,3);
assert.equal(hit.tm_request_id,42);
assert.equal(hit.move_info.execution.verified,true);
if (prep.detail.prepared === 2) assert.equal(hit.move_info.preview_cache.matched,true);
assert.equal(stale.ok,false);
assert.equal(stale.tm_revision,3);
