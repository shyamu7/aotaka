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
    panel.style.cssText = 'position:fixed;right:16px;bottom:16px;z-index:1000;display:flex;flex-wrap:wrap;max-width:min(560px,calc(100vw - 48px));gap:8px;align-items:center;padding:8px;background:#122837;color:white;border-radius:8px';
    button.style.position = 'static';
    function rateInput(name, value) {
        const label = document.createElement('label');
        label.style.cssText = 'margin:0;white-space:nowrap';
        const input = document.createElement('input');
        Object.assign(input, {type:'number', min:String(1/180), step:'any', max:'1000',
            required:!!value, value, placeholder:value || '同我方'});
        input.setAttribute('aria-label',name+' PPS');
        input.style.cssText = 'width:75px;color:#123;background:white';
        label.append(name+' PPS ',input);
        panel.append(label);
        return input;
    }
    const speed = rateInput('我方','2'), rivalSpeed = rateInput('对手','');
    const style = document.createElement('select');
    style.style.cssText = 'color:#123;background:white';
    style.setAttribute('aria-label','搜索策略');
    // The guest host does not supply a reliable relative lock phase.
    // Strategies that depend on an exact opposing clock remain lab-only.
    const observed = new Set(['tactics','coach','app','power','chain','spin','spin_max','adaptive_max','spin-180','tdpc',
        'spin-clean','spin-ren','spin-flow','spin-check','pc-watch']);
    for (const [v,t] of [
        ['','默认'],['bag','7-bag'],['pc','全消搜索'],['tempo','全消与连击'],
        ['tactics','动态攻防'],['app','高 APP · 实验'],['power','反击 · 实验'],
        ['chain','连续旋消 · 实验'],['spin','旋消与爆发'],['spin_max','T 槽攻防 · 并行满档'],['adaptive_max','综合实战 · 并行满档（实验）'],['spin-180','旋消与 180° · 实验'],['tdpc','旋消与定式'],
        ['spin-clean','减少低压单消 · 实验'],['spin-ren','兑现连击 · 实验'],
        ['spin-flow','断连评估 · 实验'],['spin-check','单消复查 · 实验'],
        ['pc-watch','对手全消观察 · 实验'],
        ['coach','深度攻防 · 实验'],['nnue','NNUE'],['tree','MCTS'],
        ['nova','综合'],['ponder','综合＋后台思考']
    ])
        if (!v.endsWith('_max') || !__ATTACK__) style.add(new Option(t,v));
    const digest = __CONFIG_DIGEST__;
    if (digest) {
        style.replaceChildren(new Option('配置 · ' + digest, 'configured', true, true));
        style.disabled = true;
    } else {
        style.value = 'tactics';
    }
    const opponent = document.createElement('select');
    opponent.setAttribute('aria-label','对手 Bot');
    opponent.style.cssText = 'color:#123;background:white;max-width:140px';
    const status = document.createElement('span');
    panel.append(style, opponent, button);
    document.body.append(panel);
    const proto = Bots.prototype;
    const original = proto.openConfigurator;
    proto.openConfigurator = function (...args) {
        proto.openConfigurator = original;
        const room = this;
        let rates, display;
        button.disabled = false;
        for (const bot of room.BOT_TYPES) {
            if (bot?.id && bot.id !== 'TML' && (bot.ep || bot.id === 'CC')) opponent.add(new Option(bot.name || bot.id,bot.id));
        }
        opponent.value = 'CC';
        button.textContent = '加载双方 Bot';
        button.onclick = () => {
            if (!inRoom() || room.room.saveResults) return;
            if (!rates) {
                const rival = room.BOT_TYPES.find(t=>t.id===(opponent.value || 'CC'));
                if (room.BOT_TYPES.some(t=>t.id==='TML') || !rival)
                    throw Error('机器人配置不匹配');
                if (!speed.reportValidity() || !rivalSpeed.reportValidity()) return;
                const pps = speed.valueAsNumber;
                const rivalPps = rivalSpeed.value === '' ? pps : rivalSpeed.valueAsNumber;
                if (![pps,rivalPps].every(n=>Number.isFinite(n) && n>=1/180 && n<=1000)) return;
                const intervalNs = Math.round((1000 / pps) * 1e6);
                const max = style.value.endsWith('_max');
                const options = {guest:true, intervalNs, period:Math.round(intervalNs / 1e6), max,
                    style:style.value === 'spin_max' ? 'spin' : style.value, ponder:style.value==='ponder'};
                if (max && intervalNs >= 333e6) {
                    // A replica only receives public game updates, never coordinator settings.
                    const replica = 'globalThis.tmOptions = '+JSON.stringify({lane:true,style:options.style})+';\n';
                    options.replica = URL.createObjectURL(new Blob([replica,source],{type:'text/javascript'}));
                }
                if (observed.has(style.value)) {
                    status.title = '上一手输入与估计。旋向取自本地建议，网页可重建其他路径。百分比为各打法预测有攻击的权重占比，未经过概率校准。';
                    status.textContent = '等待出招';
                    status.style.cssText='white-space:pre-line;font-size:12px;line-height:1.5';
                    panel.append(status);
                }
                const setup = 'globalThis.tmOptions = '+JSON.stringify(options)+';\n';
                const ep = URL.createObjectURL(new Blob([setup,source],{type:'text/javascript'}));
                room.BOT_TYPES.push({id:'TML',name:'Aotaka',ep});
                rates = [pps,rivalPps];
                room.setBots(['TML',rival.id].map((type,id)=>({id,type,name:id?(rival.name||rival.id):'Aotaka',speed:'PPS',pps:rates[id]})));
                opponent.disabled = speed.disabled = rivalSpeed.disabled = style.disabled = true;
                display = (pps === rivalPps ? pps : rates.join(' 对 '))+' PPS';
                button.textContent = '开始观战 · '+display;
                return;
            }
            if (!room.room.canBeStartedWithoutHuman() || room.bots.length!==2
                || room.bots[0].botType?.id !== 'TML'
                || !room.bots[0].player?.fullName?.startsWith('Aotaka')
                || !room.bots[1].player?.fullName || room.bots[1].botType?.id !== opponent.value) return;
            // Reopening the host configurator can replace the seats since load.
            if (room.bots.some((bot,i)=>!Number.isFinite(bot.moveDelayMs)
                || Math.abs(bot.moveDelayMs-1000/rates[i])>1e-6)) {
                button.textContent = '两席速度已变化，请刷新重载';
                return;
            }
            room.p.Live.sitout = true;
            if (observed.has(style.value)) {
                status.textContent = '等待出招';
                observeSeats(room,status,()=>inRoom() && !room.room.saveResults && room.p.Live.sitout);
            }
            room.newGame();
            room.room.saveResults = false;
            button.textContent = '再战一局 · '+display;
        };
        return original.apply(this,args);
    };
})();
