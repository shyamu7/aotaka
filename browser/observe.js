// Jstris v1.40.1 spectator seats. Only wrap our own local worker's requests.
function parallelLabel(info) {
    if (!info?.workers) return '';
    if (info.spin_workers == null) return '并行 '+info.workers+' × '+info.lane_width;
    const main = info.workers - info.spin_workers;
    return [
        main && '综合 '+main+' × '+info.lane_width,
        info.spin_workers && '旋消 '+info.spin_workers+' × '+info.spin_width
    ].filter(Boolean).join(' · ');
}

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
        const route = typeof info?.inputs === 'string' && /^[PS][LRCADF]*H$/.test(info.inputs);
        status.textContent = [
            strategyName(info,route),
            ({stray:'迷走炮搭建',honey:'蜂蜜杯搭建',honey_tuck:'蜂蜜杯插入变体',triple:'三消定式',double:'衔接双消',
              fast:'六块 TSD',late:'七块 TSD',tki:'TKI 开局',single:'SDPC 单消',sd:'SDPC 双消',
              mechanical:'机械 TSD',relay:'低堆续接 TSD',castle:'Castle DD6',lst:'LST 双消',mko:'MKO 搭建',mko_double:'MKO 双消',
              pco:'PCO 搭建',pco_i:'PCO 含 I',dpc:'DPC 搭建',tpc:'TPC 搭建',tpc_spin:'TPC 旋消',
              donation:'捐赠接四消',finish:'全消收尾'})[info?.setup],
            info?.request_ms ? '请求间隔 '+info.request_ms+' ms' : '',
            parallelLabel(info),
            info?.width == null ? '' : (info.width ? '选用束宽 '+info.width : '定式直达')
                +' · '+info.depth+' 手'+(info.forecast_depth?' + 推演 '+info.forecast_depth:'')+' · 耗时 '+info.search_ms+(info.budget_ms ? '/'+info.budget_ms : '')+' ms',
            info?.bag_known === false ? '余袋未知，仅用可见块' : '',
            last.lines == null ? '垃圾表不可用' : '来袭 '+last.lines+' 行',
            last.height == null ? '对手盘面不可用' : '对手高 '+last.height+' 格',
            info?.pc_alert?.clipped ? '对手顶部不明' :
                info?.pc_alert?.target ? '全消几何候选 '+info.pc_alert.target+' 手' : '',
            last.height != null && Array.isArray(forecast) ? '预测三手 '+forecast.join('/') : ''
        ].filter(Boolean).join(' · ');
        if (route) {
            const turns = info.inputs.match(/[CAF]/g) || [];
            const order = turns.map(k=>({C:'右旋',A:'左旋',F:'180°'})[k]).join(' → ');
            const need = info.requires_180 === true ?
                (info.quarter_same_cells ? ' · 同格旋消不同' : ' · 90° 无法同格') :
                info.requires_180 === false ? ' · 可用 90° 到达' : '';
            const piece = data.moves?.[0]?.location?.type || '';
            status.textContent += '\n本地建议 '+(info.inputs[0]==='S'?'Hold ':'')+piece+' '+(order||'未旋转')+need;
        }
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

function adaptiveStatus(info) {
    const mode = info.expert?.mode ?? info.decision.adaptive.mode;
    const phase = {survival:'保命',counter:'反击',finish:'追击',rush:'抢攻',
        defend:'防守',build:'搭建',balance:'攻守平衡'}[mode] || mode;
    const first = info.expert?.[info.expert.selected] ?? info.campaign?.first;
    const kind = first?.kind || info.plan;
    const tactic = {spin_max:'旋消专家',opening:'定式',pc:'全消',four_wide:'四宽',ren:'连击',spin:'旋消',
        surge:'强攻',chain:'连续进攻',burst:'爆发',dig:'挖掘',counter:'反击',
        survival:'保命',stack:'堆叠'}[kind] || kind || '常规';
    const label = '综合实战 · '+phase+' · '+tactic+'路线';
    if (!first) return label;
    return label+' · 首手预计抵消 '+first.cancelled+' 行、送出 '+first.sent+' 行';
}
function strategyName(info,route) {
    if (info?.adaptive) return adaptiveStatus(info);
    if (info?.fallback === 'attack') return '进攻版回退';
    if (route) return '旋消与 180°';
    if (info?.spin) return '旋消与爆发';
    if (info?.chain) return '连续旋消';
    if (info?.power) return '反击';
    if (info?.app) return '高 APP';
    return info?.tactics ? '动态攻防' : '基础搜索';
}
