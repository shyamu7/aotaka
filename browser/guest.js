// Local guest-only adapter for Jstris Bot mode. No persistent settings.
(() => {
    'use strict';
    const inRoom = () => location.origin === 'https://jstris.jezevec10.com'
        && location.search === '?play=10' && document.querySelector('a[href$="/login"]');
    if (!inRoom() || typeof Bots !== 'function') throw Error('请在访客 Bot 模式运行');
    if (document.querySelector('#tm-local')) return;
    const source = __WORKER_SOURCE__;
    const button = document.createElement('button');
    button.id = 'tm-local';
    button.textContent = '先打开 Bot select，再点 Cancel';
    button.disabled = true;
    button.style.cssText = 'position:fixed;right:16px;bottom:16px;z-index:1000;padding:10px;background:#16334f;color:white;border:1px solid #63b9ee;border-radius:6px';
    document.body.append(button);
    const proto = Bots.prototype;
    const original = proto.openConfigurator;
    proto.openConfigurator = function (...args) {
        proto.openConfigurator = original;
        const room = this;
        let loaded = false;
        button.disabled = false;
        button.textContent = '加载 Tetrisbot 和 ColdClear';
        button.onclick = () => {
            if (!inRoom() || room.room.saveResults) return;
            if (!loaded) {
                if (room.BOT_TYPES.some(t=>t.id==='TML') || !room.BOT_TYPES.some(t=>t.id==='CC'))
                    throw Error('机器人配置不匹配');
                const ep = URL.createObjectURL(new Blob([source],{type:'text/javascript'}));
                room.BOT_TYPES.push({id:'TML',name:'Tetrisbot',ep});
                room.setBots(['TML','CC'].map((type,id)=>({id,type,name:id?'ColdClear':'Tetrisbot',speed:'PPS',pps:2})));
                loaded = true;
                button.textContent = '开始观战 · 2 PPS';
                return;
            }
            if (!room.room.canBeStartedWithoutHuman() || room.bots.length!==2
                || !room.bots[0].player.fullName?.startsWith('Tetrisbot')
                || !room.bots[1].player.fullName?.startsWith('Cold Clear')) return;
            room.p.Live.sitout = true;
            room.newGame();
            room.room.saveResults = false;
            button.textContent = '再战一局 · 2 PPS';
        };
        return original.apply(this,args);
    };
})();
