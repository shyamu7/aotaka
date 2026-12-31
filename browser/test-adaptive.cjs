// Exercise the shipped classic Worker with real CPU-parallel WASM replicas.
const assert = require('node:assert/strict');
const {Worker} = require('node:worker_threads');
const fs = require('node:fs');
const vm = require('node:vm');
const {once, EventEmitter} = require('node:events');
const source = fs.readFileSync('target/browser/aotaka.js','utf8');
const style = process.argv.includes('--spin') ? 'spin' : 'adaptive_max';
const events = new EventEmitter();
const replicas = [];
const bootstrap = `
const {parentPort,workerData} = require('node:worker_threads');
globalThis.tmOptions = workerData;
globalThis.onmessage = null;
globalThis.postMessage = m=>parentPort.postMessage(m);
parentPort.on('message',data=>onmessage({data}));
`;
class Replica extends Worker {
    constructor() {
        super(bootstrap+source,{eval:true,workerData:{lane:true,style}});
        replicas.push(this);
        this.on('message',data=>this.onmessage({data}));
        this.on('error',error=>events.emit('error',error));
    }
}
function boot(parallel) {
    const context = {TextEncoder,TextDecoder,atob,performance,setTimeout,clearTimeout,
        onmessage:null,Worker:Replica,navigator:{hardwareConcurrency:8},
        tmOptions:{style,max:parallel,guest:true,intervalNs:333333333,
            period:333,replica:'blob:test'},postMessage:m=>events.emit('reply',m)};
    vm.runInNewContext(source,context);
    return data=>context.onmessage({data});
}
const board = Array.from({length:40},()=>Array(10).fill(null));
const start = {type:'start',queue:[...'TIJLOS'],board,combo:0,back_to_back:false,hold:null};
const heavy = {...start,hold:'J',board:board.map((row,i)=>
    i<8 ? row.map((_,x)=>x===i%3?null:'G') : row)};
const suggest = {type:'suggest',tm_due:0,tm_delayed:[],tm_enemy:heavy};
async function measure(send,frame,request=suggest) {
    send(frame);
    const reply = once(events,'reply',{signal:AbortSignal.timeout(3000)});
    const begin = performance.now();
    send(request);
    const [m] = await reply;
    const ms = performance.now()-begin;
    assert.equal(m.type,'suggestion');
    assert.ok(m.moves.length,JSON.stringify(m.move_info));
    const info = m.move_info;
    assert.ok(info.adaptive,JSON.stringify(info).slice(0,400));
    if (info.expert?.selected === 'spin') {
        assert.ok(info.spin && info.spin_workers>0);
        assert.equal(info.action,info.expert.spin.action);
    } else assert.ok(info.completed_paths>0 && info.depth>0);
    // Validate the actual TBP move outside the timed region. Invalid play
    // deactivates the seat until a fresh start.
    send({type:'play',move:m.moves[0]});
    const status = once(events,'reply',{signal:AbortSignal.timeout(3000)});
    send({type:'tm_state'});
    const [state] = await status;
    assert.equal(state.detail.active,true);
    assert.equal(state.detail.locks,1);
    return {ms:Math.round(ms),workers:info.workers||0,width:info.width,lane:info.lane_width,
        expert:info.expert?.selected,depth:info.depth,plan:info.plan,bag:info.bag_known,action:info.action};
}
// Seed 31065, P2 lock 262. A five-line packet arrives before the next
// lock. The narrow beam loses all successors, but a partition can clear.
async function delayedRescue(base,pool) {
    const rows = [
        ...Array(5).fill('GGGGGGG.GG'), ...Array(4).fill('GG.GGGGGGG'),
        ...Array(5).fill('GGG.GGGGGG'), 'IJTLLZZZS.', 'ITTJJJTZZ.', 'I.TJ.TTTZ.',
        'OOL....OOL', 'OOL....OOL', 'TLL....ZLL', 'TT.....ZZ.', 'T.......ZS',
        '........SS', '........S.'
    ];
    const frame = {...start,hold:'Z',queue:[...'JSIOIS'],back_to_back:true,
        randomizer:{type:'seven_bag',bag_state:[...'OTZJL']},
        board:board.map((row,y)=>row.map((_,x)=>rows[y]?.[x] === '.' ? null : rows[y]?.[x] ?? null))};
    const request = {type:'suggest',tm_due:0,tm_packets:[],tm_delayed:[[5,167]]};
    const narrow = await measure(base,frame,request);
    const wide = await measure(pool,frame,request);
    assert.equal(narrow.depth,1);
    assert.equal(wide.workers,6);
    assert.ok(wide.depth>=4,JSON.stringify(wide));

    // Only after playing the first suggestion is the next preview revealed.
    pool({type:'new_piece',piece:'O'});
    const next = once(events,'reply',{signal:AbortSignal.timeout(3000)});
    pool({type:'suggest',tm_due:5,tm_packets:[5],tm_delayed:[]});
    const [reply] = await next;
    assert.ok(reply.moves.length);
    const first = reply.move_info.campaign.first;
    assert.ok(first.streak>0);
    assert.equal(first.rise,0);
    pool({type:'play',move:reply.moves[0]});
    const status = once(events,'reply',{signal:AbortSignal.timeout(3000)});
    pool({type:'tm_state'});
    const [state] = await status;
    assert.equal(state.detail.active,true);
    assert.equal(state.detail.locks,2);
}

async function resync(pool) {
    const replies = [];
    const collect = m=>replies.push(m);
    events.on('reply',collect);
    pool(start);
    pool(suggest);
    pool({type:'stop'});
    pool(heavy);
    assert.equal(replies.length,1);
    const next = once(events,'reply',{signal:AbortSignal.timeout(3000)});
    pool({...suggest,tm_due:8,tm_packets:[8]});
    const [reply] = await next;
    assert.equal(reply.move_info.bag_known,false);
    assert.equal(reply.move_info.decision.adaptive.mode,'survival');
    assert.ok(reply.moves.length);
    await new Promise(resolve=>setTimeout(resolve,350));
    assert.equal(replies.length,2);
    events.off('reply',collect);
}

function guard(base) {
    const replies = [];
    const collect = m=>replies.push(m);
    events.on('reply',collect);
    base({type:'rules',randomizer:'seven_bag'});
    base({...start,queue:[...'TTJLOS']});
    base({...suggest,tm_request_id:42});
    const reply = replies.at(-1);
    assert.equal(reply.tm_request_id,42);
    assert.equal(reply.move_info.bag_known,false);
    base({...suggest,tm_partition:[0,2,256]});
    assert.ok(replies.at(-1).move_info.error);
    events.off('reply',collect);
}

function expertChecks() {
    const context = {settings:{}};
    vm.runInNewContext(fs.readFileSync('browser/adaptive.js','utf8'),context);
    const pick = context.chooseExpert;
    const plan = {action:'PH',danger:6,sent:0,cancelled:0,dug:0,rise:0};
    const spin = {...plan,action:'SLH'};
    assert.equal(pick({},plan,spin),'spin');
    assert.equal(pick({},plan,null),'plan');
    assert.equal(pick({},null,spin),'spin');
    assert.equal(pick({},plan,{...spin,danger:17}),'plan');
    assert.equal(pick({plan:'opening'},plan,spin),'plan');
    assert.equal(pick({},plan,{...spin,pc:true}),'spin');
    assert.equal(pick({},{...plan,cancelled:3},spin),'plan');
    assert.equal(pick({campaign:{line:[{sent:4}]}},plan,spin),'plan');
    assert.equal(pick({},{...plan,dug:2},spin),'plan');
    assert.equal(pick({},{...plan,rise:4},spin),'spin');
}

async function run() {
    expertChecks();
    const base = boot(false), pool = boot(true);
    for (const send of [base,pool]) send({type:'rules',randomizer:'seven_bag'});
    assert.equal(replicas.length,6);
    const selected = new Set();
    let rounds = 0;
    for (let round=0; round<=5; round++) {
        for (const frame of [start,heavy]) {
            const a = await measure(base,frame);
            const b = await measure(pool,frame);
            assert.equal(a.bag,round===0 && frame===start);
            assert.equal(a.bag,b.bag);
            if (b.expert) selected.add(b.expert);
            if (b.workers===6 && b.lane>=48) rounds++;
            process.stdout.write(JSON.stringify({round,load:frame===start?'empty':'garbage',a,b})+'\n');
        }
    }
    assert.ok(rounds>0,'no complete adaptive partition round');
    assert.deepEqual(selected,new Set(['plan','spin']));
    await delayedRescue(base,pool);
    await resync(pool);
    guard(base);
}
function serve() {
    events.on('reply',m=>process.stdout.write(JSON.stringify(m)+'\n'));
    const send = boot(true);
    const input = require('node:readline').createInterface({input:process.stdin});
    input.on('line',line=>{
        const data = JSON.parse(line);
        if (data.type === 'quit') input.close();
        else send(data);
    });
    input.on('close',()=>{
        process.stdin.destroy();
        shutdown();
    });
}
function shutdown() {
    return Promise.all(replicas.map(w=>w.terminate()));
}
if (process.argv.includes('--tbp')) serve();
else run().finally(shutdown);
