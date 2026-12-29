// Run from the repository root with node browser/test-watch.cjs.
// Play the actual inline script without requiring a browser or a TBP engine.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');

function element() {
    const context = new Proxy({}, {get: () => () => {}});
    return {
        parentElement:{scrollTop:0},
        getContext: () => context, append() {},
        showModal() { this.open = true; }, close() { this.open = false; },
        setAttribute(key, value) { this[key] = value; },
        querySelector: element, querySelectorAll: () => [],
        click() { return this.onclick(); },
        reportValidity() { return this.valid !== false; }
    };
}
function load(data, protocol='file:', hash='') {
    const ui = {};
    const document = {
        getElementById: id => ui[id] ??= element(),
        createElement: element, querySelector: element,
        addEventListener(_, fn) { this.key = fn; }
    };
    const ctx = vm.createContext({
        document, location: {protocol,hash}, performance: {now: () => 0},
        requestAnimationFrame() {}
    });
    const html = fs.readFileSync('browser/watch.html','utf8');
    const script = html.split('<script>')[1].split('</script>')[0];
    vm.runInContext(script.replace('/*MATCH_DATA*/null', JSON.stringify(data)), ctx);
    return {ctx,ui,document};
}
const move = {lines:2, attack:1, piece:'I', cells:[[0,0]]};
const side = (locks, action) => ({
    locks, move:action, attack:locks, sent:locks, pending:0, board:'', queue:[]
});
const demo = {
    replay:true, periods:[333.333333, 500], times:[0,333,500,667,1000],
    frames:[
        [side(0),side(0)], [side(1,move),side(0,null)], [side(1,null),side(1,move)],
        [side(2,move),side(1,null)], [side(3,move),side(2,move)]
    ], seed:'1', version:'test', result:'P2'
};
const {ctx,ui,document} = load(demo);
{
    const t = (spin, lines)=>({...move, piece:'T', spin, lines});
    const timed=load({...demo,periods:[500,500],style:'spin',budget_ms:25,replay:false,
        frames:[
            [side(0),side(0)], [side(1,t('Full',2)),side(0,null)],
            [side(1,null),side(1,t('Mini',1))],
            [side(2,move),side(1,null)], [side(3,t('None',0)),side(2,move)]
        ]}, 'http:');
    const view=timed.ui;
    assert.equal(view.mode.value,'cc:spin');
    assert.deepEqual({...timed.ctx.matchHeaders()},{'X-Mode':'cc','X-PPS':2,'X-Style':'spin'});
    timed.document.key({code:'KeyT',target:view.play,preventDefault(){}});
    assert.equal(view.seek.value,333);
    view.next.click();
    assert.match(view.stats.innerHTML,/100\.0%<\/abbr><\/b><span>T 旋消率<\/span><b><abbr[^>]*>100\.0%/);
    assert.match(view.stats.innerHTML,/100\.0%<\/abbr><\/b><span>T 双\/三消<\/span><b><abbr[^>]*>0\.0%/);
    view.filter.value='t';
    view.filter.onchange();
    view.dry1.click();
    assert.equal(view.seek.value,1000);
    assert.match(view.stats.innerHTML,/50\.0%<\/abbr><\/b><span>T 旋消率/);
}
assert.equal(ui.pps.textContent, '3 / 2');
assert.equal(ui.setup.hidden, true);
assert.equal(ui.mode.hidden, true);
assert.equal(ui.lab.hidden, true);
assert.equal(ui.dry1.disabled,true);
assert.equal(ui.dry2.disabled,true);
assert.equal(ui.seek.max, 1000);
ui.next.click();
assert.equal(ui.seek.value,333);
assert.equal(ui.status.textContent,'已暂停');
assert.match(ui.stats.innerHTML, /1\.000<\/b><span>APP<\/span><b>0\.000/);
assert.match(ui.stats.innerHTML, /0\.500<\/b><span>攻击\/行<\/span><b>—/);
ui.seek.oninput({target:{value:'666'}});
assert.equal(vm.runInContext('frame',ctx),2);
assert.match(ui.stats.innerHTML, /120\.0<\/b><span>APM<\/span><b>120\.0/);
document.key({code:'ArrowRight',target:ui.seek,preventDefault(){}});
assert.equal(ui.seek.value,667);
assert.match(ui.stats.innerHTML, /1\.000<\/b><span>APP<\/span><b>1\.000/);
ui.next.click();
assert.equal(ui.status.textContent,'选手 2 获胜');
ui.prev.click();
assert.equal(ui.seek.value,667);
ui.new.click();
assert.equal(ui.seek.value,0);
ctx.start({period:200,frames:[demo.frames[0],[side(1,move),side(1,move)]]});
assert.equal(ui.pps.textContent,5);
assert.equal(ui.seek.max,200);
ui.next.click();
assert.equal(ui.seek.value,200);
assert.match(ui.stats.innerHTML,/300\.0<\/b><span>APM<\/span><b>300\.0/);

function reviewSingles(){
    const single={...move,spin:'None',attack:0,lines:1};
    const game={...demo,frames:[
        [side(0),side(0)],
        [side(1,{...single,dug:1,blocked:3,broke_b2b:true}),side(0,null)],
        [side(1,null),side(1,{...single,spin:'Mini'})],
        [side(2,{...single,attack:1}),side(1,null)],
        [side(3,{...single,dug:0,blocked:0,broke_b2b:false}),side(2,single)]
    ]};
    const {ctx,ui,document}=load(game);
    assert.equal(ui.dry1.disabled,false);
    ui.dry1.click();
    assert.equal(ui.seek.value,333);
    assert.equal(ui.status.textContent,'已暂停');
    assert.match(ui.effect.textContent,/P1 第 1 手 · 挖 1 行垃圾 · 挡涨 3 行 · 断 B2B/);
    assert.match(ui.effect.textContent,/后续 2 手连消，攻击 1/);
    assert.equal(vm.runInContext('teams[0].text.textContent',ctx),'SINGLE');
    ui.next.click();
    assert.equal(ui.seek.value,500);
    assert.equal(ui.effect.hidden,true);
    assert.equal(vm.runInContext('teams[0].text.textContent',ctx),'');
    document.key({code:'Digit2',target:{type:'number'},preventDefault(){}});
    assert.equal(ui.seek.value,500);
    document.key({code:'Digit2',target:ui.seek,preventDefault(){}});
    assert.equal(ui.seek.value,1000);
    assert.match(ui.effect.textContent,/P1 第 3 手 · 挖 0 行垃圾 · 挡涨 0 行 · 未断 B2B/);
    assert.match(ui.effect.textContent,/P2 第 2 手 · 效果未知/);
    assert.match(ui.effect.textContent,/对局结束，后续未知/);
    assert.match(ui.dry1.textContent,/↺/);
    document.key({code:'Digit1',target:ui.seek,preventDefault(){}});
    assert.equal(ui.seek.value,333);
    ui.play.click();
    assert.equal(ui.effect.hidden,true);
    ui.dry1.click();
    assert.equal(ui.seek.value,1000);
    ctx.start(demo);
    assert.equal(ui.effect.hidden,true);
    assert.equal(ui.dry1.disabled,true);
    assert.match(ctx.effects({dug:1}),/挖 1 行垃圾 · 挡涨未知 · B2B 未知/);
    const pc=JSON.parse(JSON.stringify(game));
    pc.frames[3][0].move={...single,attack:10,sent:6,pc:true};
    pc.frames[4][0].move={...move,lines:0,attack:0};
    const paused=load(pc,'file:','#p1=1').ui;
    assert.equal(paused.seek.value,333);
    assert.match(paused.effect.textContent,/后续 1 手连消含全消，攻击 10，净送 6/);
    pc.frames[3][0].move.lines=0;
    assert.match(load({...pc,bookmark:'#P1=1'}).ui.effect.textContent,/断连前无攻击/);
    assert.equal(load(pc,'http:','#p2=1').ui.seek.value,500);
    assert.equal(load(pc,'http:','#p1=50000').ui.seek.value,0);
}
reviewSingles();

function isolated(){
    const dry={...move,spin:'None',attack:0,lines:1,dug:0,blocked:0};
    const blank={...move,spin:'None',attack:0,lines:0};
    const game={...demo,frames:[
        [side(0),side(0)],
        [side(1,dry),side(0,null)],
        [side(1,null),side(1,{...dry,blocked:4})],
        [side(2,blank),side(1,null)],
        [side(3,dry),side(2,blank)]
    ]};
    const {ctx,ui}=load(game);
    assert.match(ui.dry1.textContent,/P1 2/);
    ui.filter.value='isolated';
    ui.filter.onchange();
    assert.equal(ui.dry2.disabled,true);
    assert.match(ui.dry1.textContent,/P1 1/);
    ui.dry1.click();
    assert.equal(ui.seek.value,333);
    assert.match(ui.effect.textContent,/断连前无攻击 · 孤立单消/);
    ui.dry1.click();
    assert.equal(ui.seek.value,333);
    ui.filter.value='all';
    ui.filter.onchange();
    ui.dry1.click();
    assert.equal(ui.seek.value,1000);
    assert.match(ui.effect.textContent,/后续未知/);
    assert.doesNotMatch(ui.effect.textContent,/孤立单消/);
    ui.filter.value='isolated';
    for(const reason of [{dug:1},{blocked:1},{blocked:undefined}]){
        game.frames[1][0].move={...dry,...reason};
        ctx.start(game);
        assert.equal(ui.dry1.disabled,true);
    }
}
isolated();

function reviewRotations(){
    const lock=(n,action,streak,dug,more={})=>({
        ...side(n,{...move,action,dug,lines:streak?2:0,spin:'None',...more}),streak
    });
    const wait=(n,streak)=>({...side(n,null),streak});
    const game={...demo,times:[0,100,200,300,400,500,600,700],frames:[
        [wait(0,0),wait(0,0)],
        [lock(1,'PLRRH',1,1),lock(1,'SLLAAH',1,0)],
        [lock(2,'SLLDADCH',2,1,{dig_needs:'C',ren_needs:''}),wait(1,1)],
        [wait(2,2),lock(2,'PRRFH',2,0,{requires_180:false,quarter_same_cells:true})],
        [lock(3,'PCCH',3,0),lock(3,'PRDH',3,1)],
        [lock(4,'PFLAH',4,2,{requires_180:true,quarter_same_cells:false,dig_needs:'AF',ren_needs:'AF'}),wait(3,3)],
        [wait(4,4),lock(4,'PFFH',0,0)],
        [lock(5,'SFH',0,0,{requires_180:true,quarter_same_cells:true}),lock(5,'PRCH',1,1)]
    ]};
    const {ctx,ui,document}=load(game);
    const filter=value=>{ui.filter.value=value;ui.filter.onchange()};
    ui.filter.tagName='SELECT';
    const jump=code=>document.key({code,target:ui.filter,preventDefault(){}});
    assert.equal(ui.motion.hidden,true);
    ui.next.click();
    assert.match(ui.rotate1.textContent,/未旋转/);
    assert.match(ui.rotate2.textContent,/左旋 → 左旋/);
    filter('flip');
    assert.match(ui.dry1.textContent,/P1 2/);
    assert.match(ui.dry2.textContent,/P2 2/);
    jump('Digit2');
    assert.equal(ui.seek.value,300);
    assert.match(ui.impact2.textContent,/可不用 180°/);
    assert.equal(ui.rotate1.textContent,'P1 等待');
    assert.equal(ui.impact1.textContent,'');
    jump('Numpad2');
    assert.equal(ui.seek.value,600);
    assert.match(ui.rotate2.textContent,/180° → 180°/);
    assert.match(ui.impact2.textContent,/必要性未知/);
    filter('required');
    assert.equal(ui.dry2.disabled,true);
    assert.match(ui.dry2.textContent,/P2 \?/);
    ui.dry1.click();
    assert.equal(ui.seek.value,700);
    assert.match(ui.impact1.textContent,/必须 180° · 90° 可同格，旋消分类不同/);
    assert.match(ui.dry1.textContent,/↺/);
    jump('Digit1');
    assert.equal(ui.seek.value,500);
    assert.match(ui.rotate1.textContent,/180° → 左旋/);
    assert.match(ui.impact1.textContent,/必须 180° · 90° 无法同格/);
    assert.match(ui.impact1.textContent,/挖 2 行 · 续 REN（4 连消）/);
    filter('dig');
    assert.match(ui.dry1.textContent,/P1 2/);
    assert.match(ui.dry2.textContent,/P2 1/);
    ui.dry1.click();
    assert.equal(ui.seek.value,200);
    assert.match(ui.rotate1.textContent,/左旋 → 右旋/);
    assert.equal(ui.rotate1.title,'Hold → 左移 × 2 → 软降 → 左旋 → 软降 → 右旋 → 硬降');
    assert.match(ui.impact1.textContent,/挖掘需要右旋/);
    for(const key of ['left','right','half']){
        filter(key);
        ui.dry1.click();
        assert.equal(ui.seek.value,key==='right'?200:500);
    }
    assert.match(ui.impact1.textContent,/挖掘和续连都需要左旋、180°/);
    ctx.seek(200);
    filter('ren');
    assert.match(ui.dry1.textContent,/P1 3/);
    assert.match(ui.dry2.textContent,/P2 1/);
    ui.dry1.click();
    assert.equal(ui.seek.value,400);
    assert.match(ui.rotate1.textContent,/右旋 → 右旋/);
    assert.match(ui.rotate2.textContent,/未旋转/);
    ui.play.click();
    assert.equal(ui.motion.hidden,true);
    const old=JSON.parse(JSON.stringify(game));
    delete old.frames[5][0].move.requires_180;
    delete old.frames[2][0].move.action;
    delete old.frames[7][1].streak;
    ctx.start(old);ctx.seek(200);
    assert.match(ui.rotate1.textContent,/旋向未知/);
    assert.match(ui.dry2.textContent,/≥1/);
    filter('required');
    assert.match(ui.dry1.textContent,/≥1/);
    ui.dry1.click();
    assert.equal(ui.seek.value,700);

    const comparison=load({games:[game,old],seat:0,divergence:1}).ui;
    comparison.filter.value='required';
    comparison.filter.onchange();
    comparison.dry1.click();
    assert.equal(comparison.seek.value,500);
    comparison.gameB.click();
    assert.equal(comparison.filter.value,'required');
    assert.equal(comparison.seek.value,500);
    assert.match(comparison.impact1.textContent,/必要性未知/);
    assert.match(comparison.dry1.textContent,/≥1/);
    comparison.gameA.click();
    assert.match(comparison.impact1.textContent,/必须 180°/);
    assert.match(comparison.dry1.textContent,/P1 2/);
}
reviewRotations();

{
    const p={queue:[...'ZJILTO'],hold:'I'};
    const next={move:{action:'SLH'},queue:[...'JILTOS']};
    assert.equal(ctx.previewSlots(p,null).join(''),'IJILTO');
    assert.equal(ctx.previewSlots(p,next).join(''),'ZJILTO');
    assert.equal(ctx.previewSlots({...p,hold:null},{...next,queue:[...'ILTOSJ']}).join(''),'ZILTOS');
    const game=JSON.parse(JSON.stringify(demo));
    Object.assign(game.frames[1][0].move,{lines:1,spin:'Mini',action:'PCH'});
    const harness=load(game);
    harness.ui.next.click();
    assert.equal(harness.ctx.label(1,0),'T-MINI +1');
    assert.match(harness.ui.impact1.textContent,/T 旋 Mini/);
    assert.equal(harness.ui.route1.hidden,true);
    harness.ui.play.click();
    assert.match(harness.ui.status.textContent,/仅标落点/);
}

// A grouped soft drop stops before the kick. Every rotation is atomic,
// including a half turn which changes orientation without moving I.
{
    const cells=(x,y)=>[0,1,2,3].map(i=>[x,y+i]);
    const flat=(x,y)=>[0,1,2,3].map(i=>[x+i,y]);
    const steps=[['B',1,0,flat(3,20)],['A',1,1,cells(4,18)],['D',10,0,cells(4,8)],
        ['A',1,4,flat(1,8)],['F',1,2,flat(1,8)],['C',1,4,cells(1,5)],['H',1,0,cells(1,4)]];
    const m={...move,action:'SADDDDDDDDDDAFCH',lines:4,dug:4,requires_180:true,
        quarter_same_cells:false,steps,cells:cells(1,4),ren_needs:'ACF',dig_needs:'ACF'};
    const pair=[{...side(1,m),streak:4},side(0,null)];
    const {ctx,ui,document}=load({...demo,times:[0,200],frames:[demo.frames[0],pair]});
    const sample=t=>JSON.parse(JSON.stringify(ctx.activeCells(steps,t/6)));
    assert.deepEqual(sample(1.5),cells(4,13));
    assert.deepEqual(sample(2.75),flat(1,8));
    assert.deepEqual(sample(5),cells(1,5));
    assert.deepEqual(sample(6),m.cells);
    ui.next.click();
    assert.equal(ui.route1.hidden,false);
    assert.equal(ui.route2.hidden,true);
    ui.route1.click();
    assert.match(ui.routeNote.textContent,/第 5 步占格不变，朝向改变/);
    document.key({code:'ArrowLeft',target:ui.closeRoute});
    assert.equal(ui.seek.value,200);
    ui.closeRoute.click();
    assert.equal(ui.route.open,false);
}

function compareReplays(){
    const alt=JSON.parse(JSON.stringify(demo));
    alt.frames[1][0].move={...move,lines:1,attack:0,spin:'None'};
    alt.frames[3][0].sent=4;
    alt.times.pop();
    alt.frames.pop();
    alt.result='P1';
    const {ui,document}=load({games:[demo,alt],divergence:1,seat:0},'http:');
    assert.equal(ui.compare.hidden,false);
    assert.equal(ui.mode.hidden,true);
    assert.match(ui.gameA.textContent,/双消 · 2 手净送 2 · 负/);
    assert.match(ui.gameB.textContent,/单消 · 2 手净送 4 · 胜/);
    assert.equal(ui.seek.value,333);
    ui.next.click();
    ui.gameB.click();
    assert.equal(ui.seek.value,500);
    assert.equal(ui.gameB['aria-pressed'],'true');
    document.key({code:'KeyA',target:ui.seek,preventDefault(){}});
    assert.equal(ui.gameA['aria-pressed'],'true');
    ui.last.click();
    assert.equal(ui.seek.value,667);
    ui.finish.click();
    assert.equal(ui.seek.value,1000);
    ui.gameB.click();
    assert.equal(ui.seek.value,667);
    assert.equal(ui.status.textContent,'选手 1 获胜');
    ui.last.click();
    ui.gameA.click();
    assert.equal(ui.seek.value,667);
    ui.first.click();
    assert.equal(ui.seek.value,333);
    ui.details.click();
    assert.match(ui.cutoff.textContent,/^A · 截至 00:00\.333/);
    document.key({code:'KeyB',target:ui.closeDetails,preventDefault(){}});
    assert.equal(ui.gameA['aria-pressed'],'true');
    ui.closeDetails.click();
    ui.gameB.click();
    ui.details.click();
    assert.match(ui.cutoff.textContent,/^B · 截至 00:00\.333/);
    ui.closeDetails.click();
}
compareReplays();

function breakdown() {
    const clear = (lines, attack, sent, extra={}) =>
        ({...move, lines, attack, sent, spin:'None', pc:false, rise:0, ...extra});
    const blank = clear(0,0,0);
    // P1 at 3 PPS, P2 at 1 PPS. Send in both directions at 1s. At 2s P2
    // cancels a quad, the remainder of a double and part of a PC. The rest
    // of that PC rises at 3s, while the simultaneous triple stays pending.
    const moves = [
        [null,null], [blank,null], [blank,null],
        [clear(4,4,4),clear(1,1,1,{spin:'Mini'})],
        [clear(2,2,1),null],
        [clear(1,10,10,{spin:'Full',pc:true}),null],
        [clear(1,0,0),clear(2,7,0,{spin:'Full'})],
        [blank,null], [blank,null], [clear(3,2,2),{...blank,rise:8}]
    ];
    const frames=moves.map(([a,b],n)=>[side(n,a),side(Math.floor(n/3),b)]);
    const game={...demo,periods:[1000/3,1000],frames,times:frames.map((_,i)=>Math.round(i*1000/3))};
    const {ctx,ui,document}=load(game);
    const at=n=>ctx.clearBreakdown(frames,n);
    assert.equal(at(0)[0].total.clears,0);
    assert.equal(at(3)[0].quad.unresolved,4);
    assert.equal(at(3)[1].spin_single.unresolved,1);
    assert.equal(at(4)[1].spin_single.defended,1);
    assert.equal(at(5)[1].total.clears,1);
    assert.equal(at(5)[0].total.unresolved,15);
    const [p1,p2]=at(6);
    assert.equal(p1.quad.defended,4);
    assert.equal(p1.double_triple.defended,1);
    assert.equal(p1.pc.defended,2);
    assert.equal(p1.pc.unresolved,8);
    assert.equal(p1.pc.landed,0);
    assert.equal(p1.spin_single.clears,0);
    assert.equal(p1.single.clears,1);
    assert.equal(p2.spin_multi.cancelled,7);
    assert.equal(ctx.clearType(clear(2,0,0,{spin:'Mini'})),'spin_multi');
    const end=at(9)[0];
    assert.equal(end.pc.landed,8);
    assert.equal(end.double_triple.clears,2);
    assert.equal(end.double_triple.unresolved,2);
    assert.deepEqual({...end.total},{clears:5,lines:11,attack:18,cancelled:1,sent:17,
        defended:7,landed:8,unresolved:2});
    const prefix=frames.slice(0,7);
    Object.defineProperty(prefix,7,{get(){throw Error('read future frame')}});
    assert.equal(ctx.clearBreakdown(prefix,6)[0].pc.unresolved,8);
    // A malformed same-tick cancellation cannot consume a brand-new packet.
    const invalid=[frames[0],[side(1,clear(4,4,4)),side(1,clear(2,1,0))]];
    assert.ok(Number.isNaN(ctx.clearBreakdown(invalid,1)[0].quad.defended));

    let calls=0;
    const calculate=ctx.clearBreakdown;
    ctx.clearBreakdown=(...args)=>{calls++;return calculate(...args)};
    ctx.seek(2000,true);
    document.key({code:'KeyD',target:{type:'number'},preventDefault(){}});
    assert.equal(calls,0);
    const key=code=>document.key({code,target:ui.seek,preventDefault(){}});
    key('KeyD');
    assert.equal(calls,1);
    assert.equal(ui.breakdown.open,true);
    assert.equal(ui.status.textContent,'已暂停');
    assert.equal(ui.cutoff.textContent,'截至 00:02.000');
    assert.match(ui.flow.innerHTML,/被对方抵消/);
    assert.equal(ui.flowMissing.hidden,true);
    key('ArrowRight');key('Digit1');key('Space');
    assert.equal(ui.seek.value,2000);
    ui.closeDetails.click();
    key('ArrowLeft');
    assert.equal(ui.seek.value,1667);
    ui.details.click();
    assert.equal(ui.cutoff.textContent,'截至 00:01.667');
    assert.equal(calls,2);
    ui.closeDetails.click();

    const old=JSON.parse(JSON.stringify(game));
    delete old.frames[9][1].move.rise;
    const partial=calculate(old.frames,9)[0];
    assert.equal(partial.total.sent,17);
    assert.equal(partial.total.cancelled,1);
    assert.ok(Number.isNaN(partial.pc.landed));
    assert.ok(Number.isNaN(partial.total.unresolved));
    ctx.start(old);ctx.seek(3000);ui.details.click();
    assert.equal(ui.flowMissing.hidden,false);
    assert.match(ui.flow.innerHTML,/—/);
    ui.closeDetails.click();
    delete old.frames[5][0].move.sent;
    assert.ok(Number.isNaN(calculate(old.frames,5)[0].pc.sent));
}
breakdown();

async function lab() {
    const single = {...move, spin:'None', attack:0, lines:1};
    const game = {...demo, styles:['spin-clean','spin-ren'], frames:[
        [side(0),side(0)],
        [side(1,single),side(0,null)],
        [side(1,null),side(1,{...single,spin:'Mini'})],
        [side(2,move),side(1,null)],
        [{...side(3,{...move,lines:0}),sent:2},side(2,{...single,pc:true,attack:10})]
    ]};
    const {ctx,ui} = load(game,'http:');
    assert.equal(ui.mode.value,'lab');
    assert.equal(ui.lab.hidden,false);
    assert.equal(ui.setup.hidden,true);
    assert.match(ui.stats.innerHTML,/—<small>0 \/ 0/);
    ctx.seek(1000);
    assert.match(ui.stats.innerHTML,/50\.0%<small>1 \/ 2/);
    assert.match(ui.stats.innerHTML,/100\.0%<small>2 \/ 2/);
    assert.match(ui.stats.innerHTML,/1<\/b><span>零攻单消<\/span><b>0/);
    assert.match(ui.stats.innerHTML,/0\.667<\/b><span>净送\/块<\/span><b>1\.000/);
    ctx.seek(500);
    assert.match(ui.stats.innerHTML,/100\.0%<small>1 \/ 1/);
    ui.rate1.value='2.75';
    ui.rate2.value='3.025';
    ui.rate2.valid=false;
    assert.equal(ctx.matchHeaders(),null);
    ui.rate2.valid=true;
    ctx.fetch=async (url,{headers})=>{
        assert.equal(ui.details.disabled,true);
        assert.equal(url,'/match');
        assert.deepEqual({...headers},{
            'X-Mode':'lab','X-PPS':'2.75','X-P2-PPS':'3.025',
            'X-P1-Style':'spin-clean','X-P2-Style':'spin-ren'
        });
        return {ok:false,status:504};
    };
    await ui.new.click();
    assert.equal(ui.status.textContent,'本局计算超时，可用 --timeout 延长等待');
    assert.equal(ui.new.disabled,false);
    assert.equal(ui.details.disabled,false);
    assert.equal(ui.rate1.disabled,false);
    ui.mode.value='cc';
    ui.mode.onchange();
    assert.equal(ui.setup.hidden,false);
    assert.equal(ui.lab.hidden,true);
    ui.rate.value='2';
    assert.deepEqual({...ctx.matchHeaders()},{'X-Mode':'cc','X-PPS':'2'});
    ctx.start({...game,styles:['spin','spin']});
    ctx.seek(1000);
    assert.equal(ui.status.textContent,'P2 · spin 获胜');
}
// An identical TBP destination can hide both a path change and an unseen
// threat. Verify that the offline Worker comparison reports them separately.
{
    const ui = {run:{}, results:{}};
    const moves = [{location:{type:'J',x:3,y:6,orientation:'south'},spin:'none'}];
    const info = {inputs:'SLLDDDDDDDDDDDDDDRFH',requires_180:true,quarter_same_cells:false,
        pc_alert:{active:false,sends:[0,0,10]}};
    const rows = [info,{...info,inputs:'PH'},{...info,requires_180:false},
        {...info,quarter_same_cells:true},{...info,pc_alert:{active:false,sends:null}},
        {...info,fallback:'unknown_meter'},info];
    const cases = rows.map(()=>[{tm_period_ms:500},{tm_style:'spin-180-cover'},moves,info]);
    let worker, now=0;
    class Mock {
        constructor() { worker=this; }
        postMessage() {}
        terminate() {}
    }
    const env = vm.createContext({document:{getElementById:id=>ui[id]},URL,Blob,Worker:Mock,
        performance:{now:()=>++now},setTimeout,clearTimeout});
    const page = fs.readFileSync('browser/latency.html','utf8').split('<script>')[1].split('</script>')[0];
    vm.runInContext(page.replace('/*INPUT*/null',JSON.stringify({cases,worker:'',bag:true})),env);
    ui.run.onclick();
    for (const type of ['info','ready']) worker.onmessage({data:{type}});
    // The first pass is warm-up.
    for (const pass of [0,1]) rows.forEach((move_info,i)=>
        worker.onmessage({data:{moves:pass && i===6 ? [{}] : moves,move_info}}));
    const report = JSON.parse(ui.results.textContent);
    assert.deepEqual(report.path_mismatches,[1,2,3]);
    assert.deepEqual(report.alert_mismatches,[4,5]);
    assert.deepEqual(report.mismatches,[6]);
    assert.deepEqual([report.positions,report.paths,report.used_180,report.requires_180],[7,7,7,7]);
}
lab().then(()=>console.log('watch timeline, lab and Worker comparison OK'));
