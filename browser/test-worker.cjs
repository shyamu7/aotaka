// Run after cargo build --release and python3 browser/build.py.
// --attack checks the separate attack Worker and its native Power fallback.
const fs = require('node:fs');
const vm = require('node:vm');
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');

let now = 0, pending, last;
const worker = {
    TextEncoder, TextDecoder, atob, onmessage: null,
    performance: {now: () => now},
    setTimeout(fn) { assert.equal(pending, undefined); pending = fn; return 1; },
    clearTimeout() { pending = undefined; },
    postMessage(m) { last = JSON.parse(JSON.stringify(m)); }
};
const attack = process.argv.includes('--attack');
vm.runInNewContext(fs.readFileSync(attack ? 'target/browser-attack/aotaka.js' :
    'target/browser/aotaka.js', 'utf8'), worker);
function send(data) {
    last = undefined;
    worker.onmessage({data});
    return last;
}
function tick(t) {
    now = t;
    const fn = pending;
    pending = undefined;
    fn();
}
const start = {
    type:'start', queue:[...'TIJLOS'], board:Array.from({length:40},()=>Array(10).fill(null)),
    combo:0, back_to_back:false, hold:null
};
const enemy = {...start, queue:[...'ISZJLO'], board:start.board.map((row,i) =>
    i < 4 ? [null,...Array(9).fill('G')] : row)};
const observation = {tm_due:2,tm_packets:[1,1],tm_delayed:[[3,300]],tm_enemy:enemy};
const suggest = {type:'suggest'};
// The same public snapshot must produce the same timed witness in the
// native engine and a fresh Worker, including a Hold-only I placement.
{
    const board = start.board.map((row,i) => i ? row : ['G','G','G',null,null,null,null,'G','G','G']);
    const game = {...start, tm_period_ms:308, tm_interval_ns:307692308, tm_lock_index:101,
        tm_enemy:{...start, board, tm_period_ms:333, tm_interval_ns:333333333, tm_lock_index:2,
            tm_next_ms:333, tm_due:3, tm_packets:[3], tm_delayed:[]}};
    const styles = ['spin','spin-180','spin-180-gate','spin-180-dig','spin-180-cover','tdpc','spin-fifo','spin-clean','spin-ren','spin-flow','spin-check','spin-tie','pc-risk','pc-watch','pc-scout','pc-forecast','pc-rush','pc-guard'];
    const messages = [game,...styles.map(tm_style => ({...suggest,tm_style}))];
    const expected = execFileSync(attack ? 'target/offense/release/aotaka' :
        'target/release/aotaka',['tbp'],{
        input:messages.map(m=>JSON.stringify(m)+'\n').join(''),encoding:'utf8'
    }).trim().split('\n').slice(1).map(m=>JSON.parse(m));
    const replies = messages.map(send).slice(1);
    assert.deepEqual(replies,expected);
    const info = name => replies[styles.indexOf(name)].move_info;
    if (attack) {
        for (const name of styles) {
            assert.equal(info(name).fallback, 'attack');
            assert.equal(info(name).power, true);
            assert.equal(info(name).pc_alert, undefined);
        }
        console.log('Attack Worker and native Power fallback agree for all Spin strategies');
        return;
    }
    for (const name of styles) assert.equal(info(name).spin, true);
    assert.equal(info('pc-watch').pc_alert.checked,false);
    assert.equal(info('pc-scout').pc_alert.active,false);
    assert.equal(info('pc-guard').pc_alert.eta_ms,333);
    assert.deepEqual(info('pc-guard').pc_alert.sends,[7,0,0]);
    assert.equal(info('pc-guard').pc_alert.active,true);
    send({type:'stop'});
}
{
    // An ad hoc update may grant the opposite seat a half turn. The
    // permission is local to that snapshot, independent of our own style.
    const cols = [15,15,7,1,15,14,2,3,7,7];
    const board = start.board.map((_,y)=>cols.map(c=>y<4 && (c>>y&1) ? 'G' : null));
    const foe = {...start,board,queue:[...'JSLZIT'],hold:'L',back_to_back:true,
        tm_period_ms:308,tm_interval_ns:307692308,tm_lock_index:13,tm_next_ms:0,
        tm_due:0,tm_packets:[],tm_delayed:[]};
    const scout = {...suggest,tm_style:'pc-scout'};
    send({...start,tm_period_ms:308,tm_180:true,tm_enemy:foe});
    const ordinary = send(scout).move_info.pc_alert;
    assert.equal(ordinary.checked,true);
    assert.equal(ordinary.sends,null);
    const timed = {...scout,tm_enemy:{...foe,tm_180:true}};
    const seen = send(timed).move_info.pc_alert;
    assert.equal(seen.eta_ms,615);
    assert.ok(seen.sends[2]>=4);
    assert.equal(seen.active,false);
    assert.equal(send({...timed,tm_style:'pc-guard'}).move_info.pc_alert.active,true);
    assert.deepEqual(send(scout).move_info.pc_alert,ordinary);
    assert.deepEqual(send({...scout,tm_enemy:{...foe,tm_180:1}}).move_info.pc_alert,ordinary);
    send({type:'stop'});
}
{
    // 610500 lock 767 requires a held J under the roof. An ordinary
    // quarter-turn host must reject the same play after a fresh start.
    const cols = [63,63,63,63,159,511,511,416,511,1023];
    const board = start.board.map((_,y)=>cols.map(c=>y<10 && (c>>y&1) ? 'G' : null));
    const game = {...start,board,queue:[...'OZIJTO'],hold:'J',back_to_back:true,combo:1,tm_period_ms:200};
    const flip = {...suggest,tm_style:'spin-180'};
    send(game);
    const reply = send(flip);
    assert.equal(reply.move_info.inputs,'SLLDDDDDDDDDDDDDDRFH');
    assert.equal(reply.move_info.requires_180,true);
    assert.equal(reply.move_info.quarter_same_cells,false);
    assert.deepEqual(reply.moves,[{location:{type:'J',x:3,y:6,orientation:'south'},spin:'none'}]);
    assert.deepEqual(send({...suggest,tm_style:'spin-180-gate'}).moves,reply.moves);
    const play = {type:'play',move:reply.moves[0]};
    send(play);
    send({type:'new_piece',piece:'L'});
    assert.ok(send(flip).moves.length);
    send(game);
    send(play);
    assert.deepEqual(send(flip).moves,[]);
    send({type:'stop'});
}
{
    // 626202-1, P1 lock 339. The packet timing must come from the host.
    const surface = cols => start.board.map((_,y)=>cols.map(c=>y<20 && (c>>y&1) ? 'G' : null));
    const tick = {tm_period_ms:500,tm_interval_ns:500000000,tm_lock_index:339,
        tm_packets:[],tm_due:0,tm_delayed:[]};
    const foe = {...tick,queue:[...'LSTOIZ'],hold:'I',combo:0,back_to_back:true,
        board:surface([3,3,3,3,7,7,7,1,0,0]),tm_next_ms:0};
    const game = {...start,...tick,tm_enemy:foe,queue:[...'JIZOZO'],hold:'L',combo:1,
        randomizer:{type:'seven_bag',bag_state:[...'IJLST']},
        board:surface([65055,32767,98303,124896,131071,40959,65535,63999,262143,524287])};
    send(game);
    const check = {...suggest,tm_style:'spin-180-cover'};
    const report = send(check).move_info;
    assert.equal(report.pc_alert.active,true);
    assert.equal(report.inputs,'PRRRAH');
    assert.equal(report.tactics.net,3);
    assert.equal(report.tactics.cover_cancel,3);
    assert.equal(report.tactics.net-report.tactics.cover_cancel,0);
    send({...game,tm_enemy:{...foe,tm_next_ms:undefined}});
    const uncertain = send(check).move_info;
    assert.equal(uncertain.pc_alert.active,false);
    assert.equal(uncertain.inputs,'SLLLADDDDFH');
    // An enemy-only refresh must not turn a known four-line receipt into
    // an empty meter, or justify a defensive switch on a partial snapshot.
    send({...game,tm_due:4,tm_packets:[4]});
    const withGarbage = send(check).move_info;
    assert.equal(withGarbage.pc_alert.active,false);
    const partial = send({...check,tm_enemy:foe}).move_info;
    assert.equal(partial.pc_alert.active,false);
    assert.equal(partial.inputs,withGarbage.inputs);
    send({type:'tm_update',tm_enemy:foe});
    assert.equal(send(check).move_info.inputs,withGarbage.inputs);
    for (const meter of [
        {tm_due:undefined,tm_packets:undefined,tm_delayed:undefined},
        {tm_due:0,tm_packets:[4]}, {tm_delayed:[[5,0]]}, {tm_delayed:null}
    ]) {
        send({...game,...meter});
        const fallback = send(check).move_info;
        assert.equal(fallback.pc_alert.active,false);
        assert.equal(fallback.fallback,'unknown_meter');
        assert.equal(fallback.inputs,send({...suggest,tm_style:'spin-180'}).move_info.inputs);
    }
    send({type:'tm_update',...tick,tm_enemy:foe});
    assert.equal(send(check).move_info.inputs,'PRRRAH');
    send({type:'stop'});
}
for (const period of [2000,500,308,200]) {
    const game = {...start,tm_period_ms:period,...observation};
    const messages = [game,...['nnue','tree','nova','pc','tempo','tactics','coach','app','power','chain','spin','tdpc'].map(tm_style => ({...suggest,tm_style}))];
    const expected = execFileSync('target/release/aotaka',['tbp'],{
        input:messages.map(m=>JSON.stringify(m)+'\n').join(''),encoding:'utf8'
    }).trim().split('\n').slice(1).map(m=>JSON.parse(m));
    const replies = messages.map(send).slice(1);
    assert.deepEqual(replies,expected);
    assert.ok(replies[2].move_info.forecast.some(Boolean));
    assert.ok(replies[5].move_info.forecast.some(Boolean));
    assert.ok(replies[5].move_info.tactics);
    assert.equal(replies[7].move_info.app,true);
    assert.equal(replies[8].move_info.power,true);
    assert.ok(replies[8].move_info.tactics);
    assert.equal(replies[9].move_info.chain,true);
    assert.equal(replies[10].move_info.spin,true);
    assert.ok(replies[10].move_info.tactics);
    assert.equal(replies[11].move_info.bag_known,false);
    assert.deepEqual(replies[11].moves,replies[10].moves);
    const t = now;
    send({...game,tm_ponder:true});
    assert.deepEqual(send(suggest),replies[2]);
    tick(t+1);
    assert.equal(send(suggest).move_info.visits,16);
    tick(t+period*.90);
    assert.equal(send(suggest).move_info.visits,32);
    tick(t+period*.96);
    assert.equal(pending,undefined);
    assert.equal(send(suggest).move_info.visits,32);
    send({type:'tm_update',tm_period_ms:1,...observation});
    tick(now+10);
    assert.equal(send(suggest).move_info.visits,16);
    send({type:'stop'});
    assert.equal(pending,undefined);
    assert.deepEqual(send(suggest).moves,[]);
}
console.log('Native/Worker parity, forecast, per-game deadlines and cancellation passed');

{
    const request = {...suggest,tm_style:'spin',tm_max:true,tm_partition:[0,1,256]};
    const game = {...start,tm_period_ms:333,tm_interval_ns:333333333,tm_lock_index:6};
    const messages = [game, request];
    const expected = execFileSync('target/release/aotaka',['tbp'],{
        input:messages.map(m=>JSON.stringify(m)+'\n').join(''),encoding:'utf8'
    }).trim().split('\n').slice(1).map(m=>JSON.parse(m));
    assert.deepEqual(messages.map(send).filter(Boolean),expected);
    send({type:'stop'});
}

{
    const rules = {type:'rules',randomizer:'seven_bag'};
    const known = {...start,queue:[...'ILSTJO'],randomizer:{type:'seven_bag',bag_state:['Z']}};
    const td = {...suggest,tm_style:'tdpc'};
    const messages = [rules,known,td,{...td,tm_due:1},{...td,tm_delayed:[[2,150]]},td,start,td,
                      {type:'rules'},known,td];
    const expected = execFileSync('target/release/aotaka',['tbp'],{
        input:messages.map(m=>JSON.stringify(m)+'\n').join(''),encoding:'utf8'
    }).trim().split('\n').slice(1).map(m=>JSON.parse(m));
    const replies = messages.map(send).filter(Boolean);
    assert.deepEqual(replies,expected);
    const plans = replies.filter(r=>r.type==='suggestion').map(r=>r.move_info);
    assert.deepEqual(plans.map(m=>m.setup),['honey_tuck',undefined,undefined,'honey_tuck','fast','fast']);
    assert.deepEqual(plans.map(m=>m.bag_known),[true,true,true,true,false,false]);
    assert.equal(plans[0].tactics,undefined);
    assert.ok(plans[1].tactics);
}
console.log('Opening proof, garbage interruption and unknown bag fallback passed');

{
    // A donation needs a visible exit, not a known bag. The same board
    // with garbage on the way must be handed back to normal search.
    const columns = [0,15,31,31,271,511,255,255,255,255];
    const board = start.board.map((_,y)=>columns.map(c=> y<20 && (c>>y&1) ? 'G' : null));
    const spin = {...suggest,tm_style:'spin'};
    const messages = [{...start,queue:[...'SJTZTI'],board},spin,{...spin,tm_delayed:[[4,300]]}];
    const expected = execFileSync('target/release/aotaka',['tbp'],{
        input:messages.map(m=>JSON.stringify(m)+'\n').join(''),encoding:'utf8'
    }).trim().split('\n').slice(1).map(m=>JSON.parse(m));
    const replies = messages.map(send).filter(Boolean);
    assert.deepEqual(replies,expected);
    assert.equal(replies[0].move_info.bag_known,false);
    assert.deepEqual(replies.map(r=>r.move_info.setup),['donation',undefined]);
}
console.log('Donation and replan without a declared bag passed');

// Simulate the guest host's configurator. No connection to a game server.
for (const [pps,mode,rival] of [
    [.5,'ponder'],[2,'ponder'],[3.25,'ponder'],[5,'ponder'],[2,'pc'],[5,'tempo'],
    [2,'tactics'],[2,'coach'],[2,'app'],[5,'power'],[2,'chain'],[.85,'spin'],
    [3.17,'spin-180'],[1.65,'spin-ren'],[2.75,'spin-clean'],[3.025,'spin-flow'],
    [4.9,'spin-check'],[12,'pc-watch'],[3.25,'spin-180',2.75],[1.75,'spin',2.125],
    [2,'spin_max'],[3,'spin_max',2.75],[5,'spin_max'],[3,'adaptive_max'],[5,'adaptive_max'],[2,'tdpc'],
    [1/180,'tactics',1000],[1000,'spin-180',1/180]
]) {
    let panel, setup, bots, started = 0;
    class Bots {
        openConfigurator() {}
        setBots(config) {
            bots = config;
            this.bots = Array.from(config,c=>({botType:{id:c.type},
                moveDelayMs:1000/c.pps, player:{fullName:c.name, send(){}}}));
        }
        newGame() { started++; }
    }
    const document = {
        querySelector: q => q.includes('/login'),
        body: {append(p) {panel = p;}},
        createElement: () => ({
            style:{}, add(){}, setAttribute(){},
            children:[],
            append(...children){this.children.push(...children);},
            get valueAsNumber(){return this.value === '' ? NaN : Number(this.value);},
            reportValidity(){return this.value === '' ? !this.required :
                this.valueAsNumber>=Number(this.min) && this.valueAsNumber<=Number(this.max);}
        })
    };
    const context = {
        Bots, document, location:{origin:'https://jstris.jezevec10.com',search:'?play=10'},
        Option:class{}, Blob:class{constructor(parts){setup = parts[0];}},
        URL:{createObjectURL:()=> 'blob:local'}
    };
    vm.runInNewContext(fs.readFileSync('target/browser/guest.js','utf8'),context);
    const host = Object.assign(new Bots(),{room:{saveResults:false,canBeStartedWithoutHuman:()=>true},
        p:{Live:{}}, BOT_TYPES:[{id:'CC'}]});
    host.openConfigurator();
    const [us,them,style,,button] = panel.children;
    const speed = us.children[1], enemySpeed = them.children[1];
    assert.equal(speed.valueAsNumber,2);
    assert.equal(enemySpeed.value,'');
    speed.value = '';
    button.onclick();
    assert.equal(bots,undefined);
    speed.value = String(pps);
    style.value = mode;
    for (const bad of ['0','-1','0.001','1001','NaN']) {
        enemySpeed.value = bad;
        button.onclick();
        assert.equal(bots,undefined);
    }
    enemySpeed.value = rival === undefined ? '' : String(rival);
    button.onclick();
    assert.ok(speed.disabled && enemySpeed.disabled && style.disabled);
    assert.deepEqual(Array.from(bots,b=>b.pps),[pps,rival ?? pps]);
    const delays = [1000/pps,1000/(rival ?? pps)];
    assert.deepEqual(host.bots.map(b=>b.moveDelayMs),delays);
    for (const seat of [0,1]) {
        for (const wrong of [delays[seat]+1,null,NaN]) {
            host.bots[seat].moveDelayMs = wrong;
            button.onclick();
            assert.equal(started,0);
        }
        host.bots[seat].moveDelayMs = delays[seat];
    }
    host.bots[0].botType.id = 'CC';
    button.onclick();
    assert.equal(started,0);
    host.bots[0].botType.id = 'TML';
    button.onclick();
    assert.equal(started,1);
    assert.equal(host.p.Live.sitout,true);
    assert.equal(host.room.saveResults,false);
    assert.ok(button.textContent.includes(rival ? pps+' 对 '+rival : String(pps)));
    const settings = {};
    vm.runInNewContext(setup,settings);
    assert.equal(settings.tmOptions.period,Math.round(1000/pps));
    assert.equal(settings.tmOptions.intervalNs,Math.round((1000/pps)*1e6));
    assert.equal(settings.tmOptions.ponder,mode==='ponder');
    assert.equal(settings.tmOptions.style,mode==='spin_max'?'spin':mode);
    assert.equal(settings.tmOptions.max,mode.endsWith('_max'));
    if (mode==='adaptive_max') {
        assert.equal(settings.tmOptions.guest,true);
        assert.equal(settings.tmOptions.replica,pps > 3 ? undefined : 'blob:local');
    }
    if (mode==='spin_max') {
        assert.equal(settings.tmOptions.replica,pps > 3 ? undefined : 'blob:local');
        const maxWorker = {...worker,tmOptions:settings.tmOptions};
        vm.runInNewContext(fs.readFileSync('target/browser/aotaka.js','utf8'),maxWorker);
        maxWorker.onmessage({data:{...start,...observation}});
        maxWorker.onmessage({data:suggest});
        assert.equal(last.move_info.width,256);
        assert.equal(last.move_info.spin,true);
        assert.equal(last.move_info.search_ms,0);
        maxWorker.tmOptions.max = false;
        maxWorker.onmessage({data:suggest});
        assert.equal(last.move_info.width,undefined);
    }
}
console.log('Guest shared and independent PPS, bounds and active seats passed');

// An isolated status channel cannot add non-TBP frames to the host stream.
const flags = [];
const probe = {
    TextEncoder, TextDecoder, atob, onmessage:null, postMessage(){},
    tmOptions:{style:'tactics',channel:'test'},
    BroadcastChannel: class {
        constructor(name){assert.equal(name,'test');}
        postMessage(data){flags.push(JSON.parse(JSON.stringify(data)));}
    }
};
vm.runInNewContext(fs.readFileSync('target/browser/aotaka.js','utf8'),probe);
for (const data of [start,suggest,suggest,{...suggest,...observation},suggest,{type:'stop'},
                    {...start,queue:['T','O']},suggest]) probe.onmessage({data});
assert.deepEqual(flags,[
    {active:true,meter:false,enemy:false},
    {active:true,meter:true,enemy:true},
    {active:true,meter:false,enemy:false},
    {active:false,meter:false,enemy:false}
]);
console.log('Tactics reports observed inputs and short-preview fallback');

// The browser passes only visible rows and previews. Corrupt data falls back per field.
{
    const context = {};
    vm.runInNewContext(fs.readFileSync('browser/observe.js','utf8'), context);
    const split = {workers:6,lane_width:128,spin_workers:3,spin_width:512};
    assert.equal(context.parallelLabel(split),'综合 3 × 128 · 旋消 3 × 512');
    assert.equal(context.parallelLabel({...split,workers:3,lane_width:0}),'旋消 3 × 512');
    assert.equal(context.parallelLabel({workers:6,lane_width:256}),'并行 6 × 256');
    const adaptiveInfo = {adaptive:true,decision:{adaptive:{mode:'build'}},plan:'four_wide',
        campaign:{first:{kind:'four_wide',cancelled:0,sent:0},sent:8}};
    assert.equal(context.strategyName(adaptiveInfo,false),'综合实战 · 搭建 · 四宽路线 · 首手预计抵消 0 行、送出 0 行');
    adaptiveInfo.campaign.first = {kind:'counter',cancelled:3,sent:1};
    assert.match(context.strategyName(adaptiveInfo,false),/反击路线 · 首手预计抵消 3 行、送出 1 行/);
    delete adaptiveInfo.campaign;
    assert.equal(context.strategyName(adaptiveInfo,false),'综合实战 · 搭建 · 四宽路线');
    let received, listener, allowed = true;
    const status = {};
    const seat = {
        g:{incomingGarbage:[[3,500],[2,501]],R:{gDelay:500,gblock:0}},
        cutoffTs:1000,
        worker:{addEventListener(_,fn){listener=fn;}},
        send(type,data){received=data;}
    };
    const matrix = Array.from({length:20},()=>Array(10).fill(0));
    matrix[19][1] = 9;
    const other = {
        g:{matrix,activeBlock:{},comboCounter:-1},
        getStringQueue:()=>[...'ISZJLOT']
    };
    const room={bots:[{player:seat,botType:{id:'TML'}},{player:other,botType:{id:'ALT'},moveDelayMs:250}]};
    context.observeSeats(room,status,()=>allowed);
    seat.send('suggest');
    const data = JSON.parse(JSON.stringify(received));
    assert.equal(data.tm_due,3);
    assert.deepEqual(data.tm_delayed,[[2,1]]);
    assert.equal(data.tm_enemy.tm_period_ms,250);
    assert.equal(data.tm_enemy.board[0][1],'G');
    assert.equal(data.tm_enemy.board.length,40);
    assert.equal(data.tm_enemy.queue.join(''),'ISZJLO');
    listener({data:{type:'suggestion',move_info:{tactics:{},forecast:[1,0,2]}}});
    assert.match(status.textContent,/来袭 5 行 · 对手高 1 格 · 预测三手 1\/0\/2/);
    seat.send('suggest');
    listener({data:{type:'suggestion',moves:[{location:{type:'L'}}],
        move_info:{spin:true,inputs:'PCDDDDDDDDDDDDDDDDCFAH',requires_180:true,quarter_same_cells:false}}});
    assert.match(status.textContent,/本地建议 L 右旋 → 右旋 → 180° → 左旋 · 90° 无法同格/);
    seat.send('suggest');
    listener({data:{type:'suggestion',moves:[{location:{type:'J'}}],
        move_info:{spin:true,inputs:'SFH',requires_180:false,quarter_same_cells:true}}});
    assert.match(status.textContent,/本地建议 Hold J 180° · 可用 90° 到达/);
    seat.g.incomingGarbage=[[1,NaN]];
    seat.send('suggest');
    assert.ok(received.tm_enemy && !('tm_due' in received));
    other.g.activeBlock=null;
    seat.g.incomingGarbage=[];
    seat.send('suggest');
    assert.equal(received.tm_due,0);
    assert.equal(received.tm_enemy,undefined);
    allowed=false;
    seat.send('suggest');
    assert.equal(received,undefined);
}
console.log('Guest telemetry, delayed garbage, visible preview and independent fallback passed');

{
    const replies=[];
    let task;
    const ctx = {TextEncoder,TextDecoder,atob,onmessage:null,tmOptions:{style:'coach'},
        setTimeout(fn){task=fn;return 1;},clearTimeout(){task=null;},
        postMessage(reply){replies.push(JSON.parse(JSON.stringify(reply)));}};
    vm.runInNewContext(fs.readFileSync('target/browser/aotaka.js','utf8'),ctx);
    ctx.onmessage({data:start});
    task();
    assert.equal(replies.length,1);
    ctx.onmessage({data:{...suggest,...observation,tm_enemy:{...enemy,tm_period_ms:300}}});
    const c=replies.at(-1).move_info.coach;
    assert.equal(c.prepared,true);
    assert.equal(c.enemy.windows[3].ms,1200);
    assert.ok(c.samples>=2 && c.horizon>=10);
    assert.ok(c.enemy.windows[0].max>=4);
    ctx.onmessage({data:{type:'start',...start}});
    ctx.onmessage({data:{type:'stop'}});
    assert.equal(task,null);
}
console.log('Coach preparation, fresh opponent clock and cancellation passed');

// Deterministic delivery order, including a stale response after restart.
{
    const lanes = [], replies = [], timers = new Map();
    let timer = 0, time = 20, expectedBudget = 430;
    const parallel = {
        TextEncoder, TextDecoder, atob, onmessage:null,
        tmOptions:{style:'spin',max:true,period:500,replica:'blob:test'},
        location:{protocol:'blob:',href:'blob:test'},
        navigator:{hardwareConcurrency:4},
        performance:{timeOrigin:1000,now:()=>time},
        setTimeout(fn,ms){assert.equal(ms,expectedBudget);timers.set(++timer,fn);return timer;},
        clearTimeout(id){timers.delete(id);},
        postMessage(m){replies.push(JSON.parse(JSON.stringify(m)));},
        Worker:class {
            constructor(url,{name}) {assert.equal(url,'blob:test');this.name=name;lanes.push(this);}
            postMessage(msg){this.msg=msg;}
            terminate(){this.closed=true;}
        }
    };
    const script = fs.readFileSync('target/browser/aotaka.js','utf8');
    vm.runInNewContext(script,parallel);
    assert.equal(lanes.length,2);
    const frame=data=>parallel.onmessage({data});
    const game={...start,hold:'L',board:enemy.board};
    frame(game);
    assert.ok(lanes.every(w=>w.msg.type==='start'));
    replies.length=0;
    frame(suggest);
    assert.equal(replies.length,0);
    const old=lanes[0].msg;
    const reply=(lane,width,score,serial=lane.msg.serial)=>{
        const response={moves:[{score}],move_info:{width,depth:6,forecast_depth:1,score}};
        lane.onmessage({data:{serial,width,reply:response}});
    };
    reply(lanes[1],256,123456);
    reply(lanes[0],256,125000);
    reply(lanes[1],512,130000);
    time+=430;
    timers.get(timer)();
    assert.equal(replies.length,1);
    assert.equal(replies[0].move_info.workers,2);
    assert.equal(replies[0].move_info.lane_width,256);
    assert.equal(replies[0].move_info.score,125000);
    frame(suggest);
    frame({type:'stop'});
    assert.equal(timers.size,0);
    frame(game);
    frame(suggest);
    reply(lanes[0],256,140000,old.serial);
    reply(lanes[1],256,150000);
    for(const lane of lanes)lane.onmessage({data:{done:true,serial:lane.msg.serial}});
    assert.equal(replies.length,2);
    assert.equal(replies[1].move_info.workers,0);
    const output=[];
    const lane={...parallel,tmOptions:{lane:true},name:lanes[0].name,postMessage:m=>output.push(m)};
    vm.runInNewContext(script,lane);
    assert.equal(lanes.length,2);
    lane.onmessage({data:game});
    time=20;
    lane.performance={timeOrigin:1000,now:()=>time+=55};
    lane.onmessage({data:old});
    assert.equal(output[1].reply.move_info.width,256);
    assert.equal(output[1].reply.move_info.forecast_depth,1);
    assert.equal(output.at(-1).done,true);
    // Ten slow requests back off. A resync preserves this window.
    frame({type:'stop'});
    frame(game);
    replies.length=0;
    for (let k=0; k<=20; ++k) {
        time += k <= 10 ? 530 : 500;
        if (k === 5) frame(game);
        if (k === 10) expectedBudget = 360;
        if (k === 20) expectedBudget = 395;
        frame(suggest);
        timers.get(timer)();
    }
    assert.equal(replies[10].move_info.request_ms,530);
    assert.equal(replies[20].move_info.request_ms,500);
    assert.equal(replies[20].move_info.budget_ms,395);
    replies.length=0;
    frame(suggest);
    frame({type:'stop'});
    parallel.tmOptions.period = 333;
    parallel.tmOptions.intervalNs = 333333333;
    frame(game);
    assert.ok(lanes.every(w=>w.msg.tm_period_ms===333 && w.msg.tm_interval_ns===333333333
        && w.msg.tm_lock_index===1));
    expectedBudget = 286;
    frame(suggest);
    assert.ok(lanes.every(w=>w.msg.type==='spin_search'));
    lanes[0].onerror();
    assert.equal(replies.length,1);
    assert.equal(replies[0].move_info.workers,0);
    assert.ok(lanes.every(w=>w.closed));
}
console.log('Parallel Spin partitions, timeouts, resync and fallback passed');
