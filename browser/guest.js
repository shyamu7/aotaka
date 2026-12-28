// Local guest-only adapter for Jstris Bot mode. No persistent settings.
(() => {
    'use strict';
    const inRoom = () => location.origin === 'https://jstris.jezevec10.com'
        && location.search === '?play=10' && document.querySelector('a[href$="/login"]');
    if (!inRoom() || typeof Bots !== 'function') throw Error('请在访客 Bot 模式运行');
    if (document.querySelector('#tm-local')) return;
    __OBSERVE_SEATS__
    const source = __WORKER_SOURCE__;
    const button = document.createElement('button');
    button.id = 'tm-local';
    button.textContent = '先打开 Bot select，再点 Cancel';
    button.disabled = true;
    button.style.cssText = 'position:fixed;right:16px;bottom:16px;z-index:1000;padding:10px;background:#16334f;color:white;border:1px solid #63b9ee;border-radius:6px';
    const panel = document.createElement('div');
    panel.style.cssText = 'position:fixed;right:16px;bottom:16px;z-index:1000;display:flex;gap:8px;align-items:center;padding:8px;background:#122837;color:white;border-radius:8px';
    button.style.position = 'static';
    const speed = document.createElement('input');
    Object.assign(speed, {type:'number', value:'2', min:String(1/180), step:'any', max:'1000'});
    speed.setAttribute('aria-label','每秒落块数');
    speed.style.cssText = 'width:70px;color:#123;background:white';
    const style = document.createElement('select');
    style.style.cssText = 'color:#123;background:white';
    style.setAttribute('aria-label','搜索策略');
    for (const [v,t] of [['','默认'],['bag','7-bag'],['pc','全消搜索'],['tempo','全消与连击'],['tactics','动态攻防'],['app','高 APP · 实验'],['power','反击 · 实验'],['chain','连续旋消 · 实验'],['coach','深度攻防 · 实验'],['nnue','NNUE'],['tree','MCTS'],['nova','综合'],['ponder','综合＋后台思考']])
        style.add(new Option(t,v));
    style.value = 'tactics';
    const opponent = document.createElement('select');
    opponent.setAttribute('aria-label','对手 Bot');
    opponent.style.cssText = 'color:#123;background:white;max-width:140px';
    const status = document.createElement('span');
    panel.append('PPS', speed, style, button, opponent);
    document.body.append(panel);
    const proto = Bots.prototype;
    const original = proto.openConfigurator;
    proto.openConfigurator = function (...args) {
        proto.openConfigurator = original;
        const room = this;
        let loaded = false, pps;
        button.disabled = false;
        for (const bot of room.BOT_TYPES) {
            if (bot?.id && bot.id !== 'TML' && (bot.ep || bot.id === 'CC')) opponent.add(new Option(bot.name || bot.id,bot.id));
        }
        opponent.value = 'CC';
        button.textContent = '加载双方 Bot';
        button.onclick = () => {
            if (!inRoom() || room.room.saveResults) return;
            if (!loaded) {
                const rival = room.BOT_TYPES.find(t=>t.id===(opponent.value || 'CC'));
                if (room.BOT_TYPES.some(t=>t.id==='TML') || !rival)
                    throw Error('机器人配置不匹配');
                pps = speed.valueAsNumber;
                if (!speed.reportValidity() || !Number.isFinite(pps)) return;
                const options = {period:Math.round(1000/pps),style:style.value,ponder:style.value==='ponder'};
                if (['tactics','coach','app','power','chain'].includes(style.value)) {
                    status.title = '上一手输入与估计。百分比为各打法预测有攻击的权重占比，未经过概率校准。';
                    status.textContent = '等待出招';
                    status.style.cssText='white-space:pre-line;font-size:12px;line-height:1.5';
                    panel.style.flexWrap='wrap';
                    panel.style.maxWidth='min(560px,94vw)';
                    panel.append(status);
                }
                const setup = 'globalThis.tmOptions = '+JSON.stringify(options)+';\n';
                const ep = URL.createObjectURL(new Blob([setup,source],{type:'text/javascript'}));
                room.BOT_TYPES.push({id:'TML',name:'Tetrisbot',ep});
                room.setBots(['TML',rival.id].map((type,id)=>({id,type,name:id?(rival.name||rival.id):'Tetrisbot',speed:'PPS',pps})));
                opponent.disabled = speed.disabled = style.disabled = true;
                loaded = true;
                button.textContent = '开始观战 · '+pps+' PPS';
                return;
            }
            if (!room.room.canBeStartedWithoutHuman() || room.bots.length!==2
                || !room.bots[0].player.fullName?.startsWith('Tetrisbot')
                || !room.bots[1].player?.fullName || room.bots[1].botType?.id !== opponent.value) return;
            room.p.Live.sitout = true;
            if (['tactics','coach','app','power','chain'].includes(style.value)) {
                status.textContent = '等待出招';
                observeSeats(room,status,()=>inRoom() && !room.room.saveResults && room.p.Live.sitout);
            }
            room.newGame();
            room.room.saveResults = false;
            button.textContent = '再战一局 · '+pps+' PPS';
        };
        return original.apply(this,args);
    };
})();
