// Jstris v1.40.1 spectator seats. Only wrap our own local worker's requests.
function observeSeats(room, status, allowed) {
    const [me, other] = room.bots;
    const seat = me?.player;
    if (!seat || typeof seat.send !== 'function' || me.botType?.id !== 'TML'
        || !other?.botType?.id || other.botType.id === 'TML' || room.bots.length !== 2) return;
    if (seat.send.tmObserver) return;
    const send = seat.send;
    let worker, last;
    function meter(seat,extra) {
        const {incomingGarbage: packets, R} = seat.g;
        const now = seat === me.player ? (seat.cutoffTs ?? seat.g.timestamp()) : seat.g.timestamp();
        if (R.gblock === 0 && Number.isFinite(now) && Number.isFinite(R.gDelay)
            && R.gDelay >= 0 && Array.isArray(packets) && packets.length <= 40) {
            const due = [], delayed = [];
            for (const [n, at] of packets) {
                if (!Number.isInteger(n) || n < 1 || n > 40 || !Number.isFinite(at))
                    throw Error('invalid packet');
                const wait = Math.ceil(at + R.gDelay - now);
                if (wait > 180000) throw Error('invalid clock');
                if (wait > 0) delayed.push([n,wait]);
                else due.push(n);
            }
            const sum = due.reduce((a,b)=>a+b,0);
            if (sum <= 40) {
                Object.assign(extra,{tm_due:sum,tm_packets:due,tm_delayed:delayed});
                return delayed.reduce((a,[n])=>a+n,sum);
            }
        }
    }
    function receive({data}) {
        if (data?.type !== 'suggestion' || !last || !allowed()) return;
        const info = data.move_info;
        const forecast = info?.forecast;
        status.textContent = [
            info?.chain ? '连续旋消' : info?.power ? '反击' : info?.app ? '高 APP' : info?.tactics ? '动态攻防' : '基础搜索',
            last.lines == null ? '垃圾表不可用' : '来袭 '+last.lines+' 行',
            last.height == null ? '对手盘面不可用' : '对手高 '+last.height+' 格',
            last.height != null && Array.isArray(forecast) ? '预测三手 '+forecast.join('/') : ''
        ].filter(Boolean).join(' · ');
        const c = info?.coach;
        if (c) {
            const windows = c.enemy?.windows?.map(w=>w.ms+'ms '+w.pct+'%').join('  ');
            status.textContent = [
                c.intent+' · 风险值 '+c.risk+' · 来袭 '+(last.lines ?? '未知')+' · 对手高 '+(last.height ?? '未知'),
                windows ? '对手倾向 '+c.enemy.style+' · 攻击估计 '+windows : '无对手预测',
                '推演 '+c.path.join(' → '),
                '四手峰值 '+c.burst+' · 连消 '+c.ren+' · 全消样本 '+c.pc_samples+'/'+c.samples+' · 危险样本 '+c.failures,
                '束搜索 '+info.depth+' 手 · 采样 '+c.horizon+' 手 · '+info.nodes+' 节点'+(c.prepared?' · 已预搜':'')
            ].join('\n');
        }
        last = null;
    }
    seat.send = function(type, payload) {
        if (type !== 'suggest') return send.call(this,type,payload);
        last = {};
        if (allowed() && room.bots[0] === me && room.bots[1] === other && room.bots.length === 2) {
            if (worker !== this.worker) {
                worker?.removeEventListener('message',receive);
                worker = this.worker;
                worker?.addEventListener('message',receive);
            }
            const extra = {};
            try {
                last.lines = meter(this,extra);
            } catch { /* Missing timing must not prevent the normal request. */ }
            try {
                const p = other.player, g = p.g;
                const queue = p.getStringQueue().slice(0,6);
                const hold = g.blockInHold ? p.getBlockDataFromBlock(g.blockInHold).name : null;
                const piece = x => typeof x === 'string' && /^[IOTLJSZ]$/.test(x);
                if (g.activeBlock && queue.length === 6 && queue.every(piece) && (!hold || piece(hold))
                    && Number.isInteger(g.comboCounter) && g.matrix.length === 20
                    && g.matrix.every(r=>r.length===10 && r.every(Number.isInteger) && r.includes(0))) {
                    const board = Array.from({length:40},(_,y)=>Array.from({length:10},(_,x)=>
                        y<20 && g.matrix[19-y][x] ? 'G' : null));
                    extra.tm_enemy = {board,queue,hold,combo:Math.max(0,g.comboCounter+1),
                        back_to_back:!!g.isBack2Back};
                    if (Number.isFinite(other.moveDelayMs) && other.moveDelayMs >= 1)
                        extra.tm_enemy.tm_period_ms = Math.round(other.moveDelayMs);
                    try {meter(p,extra.tm_enemy);} catch { /* optional opponent meter */ }
                    last.height = 20-g.matrix.findIndex(row=>row.some(Boolean));
                    if (last.height===21) last.height=0;
                }
            } catch { /* A missing preview doesn't invalidate our meter. */ }
            payload = {...extra,...payload};
        }
        return send.call(this,type,payload);
    };
    seat.send.tmObserver = true;
}
