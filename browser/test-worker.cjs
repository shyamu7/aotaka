// Run after cargo build --release and python3 browser/build.py.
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
vm.runInNewContext(fs.readFileSync('target/browser/tetrisbot.js', 'utf8'), worker);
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
for (const period of [2000,500,308,200]) {
    const game = {...start,tm_period_ms:period,...observation};
    const messages = [game,...['nnue','tree','nova','pc','tempo','tactics','coach','app','power','chain'].map(tm_style => ({...suggest,tm_style}))];
    const expected = execFileSync('target/release/tetrisbot',['tbp'],{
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

// Simulate the guest host's configurator. No connection to a game server.
for (const [pps,mode] of [[.5,'ponder'],[2,'ponder'],[3.25,'ponder'],[5,'ponder'],[2,'pc'],[5,'tempo'],[2,'tactics'],[2,'coach'],[2,'app'],[5,'power'],[2,'chain']]) {
    let panel, setup, bots;
    class Bots {
        openConfigurator() {}
        setBots(config) { bots = config; }
    }
    const document = {
        querySelector: q => q.includes('/login'),
        body: {append(p) {panel = p;}},
        createElement: () => ({
            style:{}, add(){}, setAttribute(){},
            append(...children){this.children = children;},
            get valueAsNumber(){return Number(this.value);},
            reportValidity(){return this.valueAsNumber>0;}
        })
    };
    const context = {
        Bots, document, location:{origin:'https://jstris.jezevec10.com',search:'?play=10'},
        Option:class{}, Blob:class{constructor(parts){setup = parts[0];}},
        URL:{createObjectURL:()=> 'blob:local'}
    };
    vm.runInNewContext(fs.readFileSync('target/browser/guest.js','utf8'),context);
    const host = Object.assign(new Bots(),{room:{saveResults:false},BOT_TYPES:[{id:'CC'}]});
    host.openConfigurator();
    const [,speed,style,button] = panel.children;
    assert.equal(speed.valueAsNumber,2);
    speed.value = String(pps);
    style.value = mode;
    button.onclick();
    assert.ok(speed.disabled && style.disabled);
    assert.deepEqual(Array.from(bots,b=>b.pps),[pps,pps]);
    const settings = {};
    vm.runInNewContext(setup,settings);
    assert.equal(settings.tmOptions.period,Math.round(1000/pps));
    assert.equal(settings.tmOptions.ponder,mode==='ponder');
    assert.equal(settings.tmOptions.style,mode);
}
console.log('Guest configuration applies the selected PPS to both seats');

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
vm.runInNewContext(fs.readFileSync('target/browser/tetrisbot.js','utf8'),probe);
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
    vm.runInNewContext(fs.readFileSync('target/browser/tetrisbot.js','utf8'),ctx);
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
