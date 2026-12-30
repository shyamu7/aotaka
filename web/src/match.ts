import { escape as esc, modes, readMatch, tactics, type Match, type Profile } from './model.ts'
import { el } from './ui.ts'
import { campaignSummary } from './campaign.ts'
import { continuousSummary } from './continuous.ts'
import { adaptiveSummary } from './decision.ts'
import { selectedResources } from './analysis.ts'

const names = { pc: '全消', opening: '开局定式', four_wide: '四宽', combo: '连击', tspin: 'T 旋', dig: '挖掘' }
const seats = ['left', 'right'] as const
type Side = typeof seats[number]
type Value = string | boolean | number | string[] | number[]
type Overrides = Record<string, Value>
type Field = { key: string; label: string; choices?: readonly string[]; range?: [number, number] }
const labels: Record<string, string> = {
  beam: '仅束搜索', graph: '搜索图', multi: '多条未来块序', puct: 'PUCT',
  dag: '共享搜索图（DAG）', weighted: '加权采样', ranked: '按排名采样', best: '选最高分',
  center: '中央三列与爆发兜底', visits: '访问量与中央四列',
  normal: '保持常规', seed: '构建种子井', no_rival: '停止四宽对抗', plain: '遇四宽后回常规',
  edge: '9-0 边井', six_three: '6-3 堆叠', seven_two: '7-2 堆叠',
  first: '首条硬降解', fastest: '操作最快', attack: '原始攻击最高',
  off: '关闭', auto: '自动', prefer: '偏好', force: '强制', true: '允许', false: '禁止',
  timing: '时机', cadence: '节奏', frame: '按帧', sample: '采样', median: '中位数',
  own: '仅己方', meter: '己方及来袭', both: '双方公开信息',
}
const bool = ['true', 'false']
const algorithms = ['beam', 'graph', 'multi', 'puct', 'dag', 'auto']
const samplingModes = ['weighted', 'ranked', 'best']
const explorationFields: Field[] = [
  { key: 'exploration.algorithm', label: '探索算法', choices: algorithms },
  { key: 'exploration.background', label: '后台探索与首层并行（驻留 DAG）', choices: bool },
  { key: 'exploration.ponder', label: '落子间持续扩图', choices: bool },
  { key: 'exploration.ponder_expansions', label: '后台展开上限', range: [1, 65536] },
  { key: 'exploration.persistent', label: '驻留搜索图（仅 DAG）', choices: bool },
  { key: 'exploration.sampling', label: 'DAG 叶节点选择', choices: samplingModes },
  { key: 'exploration.width', label: '探索宽度', range: [1, 64] },
  { key: 'exploration.horizon', label: '探索手数', range: [1, 12] },
  { key: 'exploration.branches', label: '未来块序数', range: [1, 16] },
  { key: 'exploration.expansions', label: '探索展开上限', range: [1, 4096] },
  { key: 'exploration.simulations', label: 'PUCT 模拟上限', range: [1, 8192] },
  { key: 'exploration.capacity', label: '跨手缓存边数', range: [0, 65536] },
  { key: 'exploration.memory_kib', label: '缓存上限（KiB）', range: [0, 262144] },
  { key: 'exploration.share', label: '探索预算上限（%）', range: [1, 80] },
  { key: 'exploration.adaptive', label: '自适应预算', choices: bool },
]
const adaptiveFields: Field[] = [
  { key: 'decision.adaptive', label: '动态决策', choices: bool },
  { key: 'decision.last_stand', label: '全线越界时反击', choices: bool },
  { key: 'decision.conditioning', label: '敌情条件总强度', range: [0, 100] },
  { key: 'decision.condition_term1', label: '敌情方向一', range: [0, 100] },
  { key: 'decision.condition_term2', label: '敌情方向二', range: [0, 100] },
  { key: 'decision.condition_attack', label: '攻击回传偏移', range: [0, 100] },
  { key: 'decision.condition_terrain', label: '地形回传偏移', range: [0, 100] },
  { key: 'decision.prediction', label: '对手预测权重', range: [0, 100] },
  { key: 'decision.danger', label: '决策危险线', range: [4, 20] },
  { key: 'decision.position', label: '地形权重', range: [0, 100] },
  { key: 'decision.offense', label: '进攻权重', range: [0, 100] },
  { key: 'decision.relief', label: '防守权重', range: [0, 100] },
  { key: 'decision.tempo', label: '操作成本权重', range: [0, 100] },
  { key: 'decision.horizon', label: '后续收益权重', range: [0, 100] },
  { key: 'decision.reserve', label: '连锁储备权重', range: [0, 100] },
  { key: 'decision.scouting', label: '对手特征权重', range: [0, 100] },
]
const decisionFields: Field[] = [
  { key: 'decision.safety', label: '生存筛选', choices: ['off', 'center', 'visits'] },
  { key: 'decision.book_first', label: '低盘定式优先', choices: bool },
  { key: 'decision.solvency', label: 'S2 偿付救援', choices: bool },
  { key: 'decision.topout', label: 'S2 顶出回退', choices: bool },
  { key: 'decision.after_pc', label: '全消后策略', choices: ['normal', 'seed', 'no_rival', 'plain'] },
  { key: 'decision.intent', label: '战术倾向权重', range: [0, 100] },
  { key: 'decision.wide_response', label: '应对敌方四宽', choices: bool },
  { key: 'decision.confirmations', label: '切换确认次数', range: [1, 32] },
  { key: 'decision.ren_gap', label: '对方连击领先手数', range: [0, 64] },
  { key: 'decision.gate', label: '可见敌情权重', range: [0, 100] },
  { key: 'decision.belief', label: '进攻状态估计权重', range: [0, 100] },
]
function availableDecisions(config: Match): Field[] {
  if (!config.left.decision && !config.right.decision) return []
  const adaptive = adaptiveFields.filter(({ key }) =>
    (config.game.visibility === 'both' || !/^decision\.(scouting|prediction|condition)/.test(key)) &&
      seats.some(side => value(config, side, key) != null))
  return adaptive.concat(decisionFields.filter(({ key }) => {
    if (key === 'decision.solvency' || key === 'decision.topout') return config.game.rules === 'tetrio-s2'
    return config.game.visibility === 'both' ||
      ['decision.safety', 'decision.book_first', 'decision.after_pc', 'decision.intent'].includes(key)
  }))
}
const campaignFields: Field[] = [
  { key: 'campaign.enabled', label: '多手战术', choices: bool },
  { key: 'campaign.reserve', label: '预留分支', range: [0, 6] },
  { key: 'campaign.max_age', label: '最长延续手数', range: [1, 32] },
  { key: 'campaign.danger', label: '停止蓄势高度', range: [4, 22] },
  { key: 'campaign.power', label: '净送出与爆发', range: [0, 100] },
  { key: 'campaign.defense', label: '挖掘与防守', range: [0, 100] },
  { key: 'campaign.shape', label: '堆叠与主井', range: [0, 100] },
  { key: 'campaign.continuity', label: '计划延续', range: [0, 100] },
  { key: 'campaign.spins', label: '旋消与捐赠', range: [0, 100] },
  { key: 'campaign.wide', label: '四宽收益', range: [0, 100] },
  { key: 'campaign.stacking', label: '目标井型', choices: ['auto', 'edge', 'six_three', 'seven_two', 'off'] },
  { key: 'campaign.spin_depth', label: '构型投影层数', range: [0, 3] },
  { key: 'campaign.spike_min', label: '爆发净送出行数', range: [1, 40] },
  { key: 'campaign.ren_cut', label: '主动断连代价', range: [0, 100] },
  { key: 'campaign.donation', label: '捐献构造权重', range: [0, 100] },
  { key: 'campaign.finisher', label: '连击收尾权重', range: [0, 100] },
  { key: 'campaign.ren_weak', label: '弱连结束代价', range: [0, 100] },
  { key: 'campaign.chain', label: '连击与 B2B', range: [0, 100] },
]
const strategic: Record<string, string> = {
  pc_four_line: '十手四行全消规划', pc_samples: '供给样本上限（0 自动）',
  pc_overlap: '提前并行求解全消', pc_expectimax: '后续全消期望',
  pc_chain: '比较全消后续', book_mirror: '搜索镜像定式',
  pc_order: '全消选解', pc_reuse: '复用已确认的全消续招', pc_exclusive: '全消独立奖励', pc_odds: '下一块全消机会',
  book_depth: '定式后续手数', exclude: '排除变式（家族:章节）', slot_limit: '虚拟填槽上限',
  bag_slots: '按余袋估算 T', slot_lines: '虚拟消行', projected_surface: '填槽后评价地形',
  ren: '连击五档', break_first: '首消后断连', short_b2b: '短连击转 B2B',
  bridge: '旋消后接 TSD', counter: '接垃圾后反击', wide_donation: '四宽内 TSD', early_fire: '四宽提前开火',
}
const plans: Field[] = Object.entries(strategic).map(([name, label]) => ({
  key: 'strategy.' + name, label, range: name === 'pc_samples' ? [0, 5040] : undefined,
  choices: name === 'pc_order' ? ['first', 'fastest', 'attack']
    : ['pc_four_line', 'pc_chain', 'pc_overlap', 'pc_expectimax', 'book_mirror', 'pc_reuse', 'pc_exclusive', 'bag_slots', 'projected_surface'].includes(name) ? bool : undefined,
}))
const weights: Record<string, string> = {
  covered_depth: '逐洞埋深', cover_cap: '单洞深度上限', above_floor: '最低面以上孔洞', floor: '最低列高度',
  columns: '列高权重', well: '井位权重', jeopardy: '高堆耗时', counter_cancel: '抵消奖励',
  rush_sent: '对手受压时净送出', tetris_wait: '四消等待', tetris_wait_height: '等待计分高度',
}
const scoring: Field[] = Object.entries(weights).map(([name, label]) => ({ key: 'scoring.' + name, label }))
const vector = (key: string) => key === 'scoring.columns' || key === 'scoring.well'
const extra: Field[] = [
  { key: 'search.width', label: '束宽' },
  { key: 'search.initial_width', label: '起始束宽' },
  { key: 'search.depth', label: '深度' },
  { key: 'search.max_expansions', label: '每手父节点上限' },
  { key: 'search.budget_us', label: '预算（微秒）' },
  { key: 'pc.allow_opening', label: '开局全消', choices: bool },
  { key: 'pc.allow_midgame', label: '中盘全消', choices: bool },
  { key: 'pc.allow_continuation', label: '连续全消', choices: bool },
  { key: 'opening.allowed', label: '定式名称（逗号分隔）' },
  { key: 'four_wide.allow_center', label: '中间四宽', choices: bool },
  { key: 'four_wide.allow_side', label: '靠边四宽', choices: bool },
  { key: 'four_wide.allow_midgame', label: '中盘四宽', choices: bool },
  { key: 'opponent.enabled', label: '对手信息', choices: bool },
  { key: 'opponent.response', label: '对手应对', choices: ['off', 'timing', 'cadence'] },
  { key: 'forecast.holes', label: '洞位预测', choices: ['frame', 'sample', 'median'] },
  { key: 'forecast.revealed_first', label: '已知洞位优先', choices: bool },
]

function fields(config: Match): Field[] {
  const choices = config.game.context === 'offline' ? modes : modes.filter(m => m !== 'force')
  return [
    ...tactics.map(k => ({ key: 'tactics.' + k, label: names[k], choices })),
    ...explorationFields.filter(f => (f.key !== 'exploration.background' || config.game.rules !== 'jstris') && seats.some(side => value(config, side, f.key) != null)),
    ...availableDecisions(config),
    ...campaignFields.filter(f => seats.some(side => value(config, side, f.key) != null)),
    ...plans.filter(f => seats.some(side => value(config, side, f.key) != null)),
    ...(config.left.scoring || config.right.scoring ? scoring : []),
    ...extra.filter(({ key }) => {
      if (key.startsWith('opponent.') && config.game.visibility !== 'both') return false
      return config.game.rules === 'tetrio-s2' || !(key.startsWith('forecast.') || key === 'opponent.response')
    }),
  ]
}

function value(config: Match, side: Side, key: string) {
  const [group, prop] = key.split('.')
  const base = config[side][group] as Record<string, Value> | undefined
  // Zero-valued optional fields are omitted from native snapshots.
  if (key === 'search.initial_width' || key === 'search.max_expansions') return base?.[prop] ?? 0
  return prop ? base?.[prop] : config[side][key] as Value
}

function display(v?: Value): string {
  if (v == null) return '默认'
  if (Array.isArray(v)) return v.length ? v.join('、') : '无'
  return Object.hasOwn(labels, String(v)) ? labels[String(v)] : String(v)
}

export function compareSeats(config: Match) {
  const rows = [{ key: 'base', label: '基底' }, ...fields(config)]
  return rows.map(({ key, label }) => {
    const left = value(config, 'left', key)
    const right = value(config, 'right', key)
    const origins = seats.map(s => config.sources?.[s]?.[key])
    return { key, label, left: display(left), right: display(right), origins,
      differs: JSON.stringify(left) !== JSON.stringify(right) }
  })
}

function table(rows: ReturnType<typeof compareSeats>) {
  return `<div class="match-grid"><span>选项</span><strong>P1 · 左席</strong><strong>P2 · 右席</strong>
    ${rows.map(r => [r.label, r.left, r.right].map((v, i) => {
      const source = r.origins[i - 1]
      const note = source === '--set' ? '本次覆盖' : source === 'override' ? '模板覆盖'
        : source === 'limits.max_expansions' || source === 'limits.budget_us' ? '对局上限' : source
      const caption = note ? `<small>${esc(String(note))}</small>` : ''
      return `<span class="${r.differs ? 'different' : ''}">${esc(v)}${caption}</span>`
    }).join('')).join('')}</div>`
}

function context(m: Match) {
  const budget = m.limits.budget_us
  const workers = m.limits.workers
  const cap = m.limits.max_expansions
  return [display(m.game.visibility), m.game.allow_180 === true ? '双方 180°' : '', workers && `最多 ${workers} 线程`,
    budget === 0 ? '无额外时限' : budget && `公共预算 ${budget} μs`,
    cap && `每席每手最多 ${cap} 个父节点`].filter(Boolean).map(esc).join(' · ')
}

function bookInfo({ book }: Match) {
  if (!book) return ''
  const sources = [`Cold Clear ${book.coldClear} 条`]
  if (book.kasugai) sources.push(`KasugAI ${book.kasugai} 条`)
  return `<p class="book-info">定式候选 · ${esc(sources.join(' · '))} · <code>${esc(book.sha256.slice(0, 12))}</code></p>`
}

export function archived(config?: Match) {
  if (!config) return ''
  return `<details class="panel match-archive"><summary>双席配置 · ${context(config)}　<code>${esc(config.digest.slice(0, 12))}</code></summary>
    <p>录制时的有效设置。底色标出两席差异。</p>
    ${bookInfo(config)}${table(compareSeats(config))}${warnings(config)}</details>`
}

function workSummary(value: unknown) {
  if (!value || typeof value !== 'object') return ''
  const { width, passes, stop, expansions, max_expansions: cap } = value as Record<string, unknown>
  if (![width, passes, expansions, cap].every(n => typeof n === 'number' && Number.isSafeInteger(n) && n >= 0)
      || typeof stop !== 'string') return ''
  const stops: Record<string, string> = {
    max_expansions: '剩余额度不足一层', deadline: '到达时限', complete: '搜索完成', no_move: '无可用动作',
    fallback: '使用保底动作', no_continuation: '未找到后续动作',
  }
  const result = Object.hasOwn(stops, stop) ? stops[stop] : stop
  return `交付束宽 ${width} · 搜索 ${passes} 轮 · 父节点预扣 ${expansions}${cap ? ' / ' + cap : ''} · ${result}`
}

const count = (x: unknown): x is number => typeof x === 'number' && Number.isSafeInteger(x) && x >= 0

function dagSummary(value: unknown, sampling: unknown) {
  if (!value || typeof value !== 'object' || typeof sampling !== 'string' || !samplingModes.includes(sampling)) return ''
  const { nodes, shared, backups, reused, draws, migrations, owners, generation, carried, peak_lanes } = value as Record<string, unknown>
  if (![nodes, shared, backups, reused, draws, migrations, owners].every(count)) return ''
  const live = count(generation) && count(carried) && count(peak_lanes)
    ? ` · 驻留第 ${generation} 手 · 沿用 ${carried} 个后继 · 最多 ${peak_lanes} 路展开` : ''
  return `<p>共享图 · ${labels[sampling]} · 选择 ${draws} 次 · ${nodes} 个节点 · 共享 ${shared} 个 · 复用 ${reused} 个 · 回传 ${backups} 次 · ${owners} 个归属线程 · 迁移 ${migrations} 次${live}</p>`
}

function explorationSummary(value: unknown) {
  if (!value || typeof value !== 'object') return ''
  const { algorithm, expansions, hits, rerooted, branches, simulations, command, applied, stop, sampled,
    sampling, dag, resident_bytes, memory_kib, capacity, background } = value as Record<string, unknown>
  if (typeof algorithm !== 'string' || !algorithms.includes(algorithm) || typeof stop !== 'string' ||
      typeof rerooted !== 'boolean' || typeof applied !== 'boolean' ||
      (typeof command !== 'string' && command !== null) ||
      ![expansions, hits, branches, simulations].every(count)) return ''
  const stops: Record<string, string> = {
    disabled: '探索已停用', deadline_or_cancel: '到达时限或取消', expansions: '达到探索展开上限',
    no_move: '无可用动作', complete: '探索完成',
  }
  const result = command === null ? '无建议' : `${applied ? '已采纳' : '未采纳'} ${command}`
  const parts = [labels[algorithm], `展开 ${expansions} 个节点`, `命中 ${hits} 次`, rerooted && '沿用上手子图',
    `${branches} 条块序`, algorithm === 'multi' && typeof sampled === 'boolean' && (sampled ? '已使用推测块' : '仅走到可见块'), simulations && `模拟 ${simulations} 次`, result, Object.hasOwn(stops, stop) ? stops[stop] : stop]
  if (background === 'root_overlap') parts.push('后台探索与首层并行')
  if (background === 'pc_reserved') parts.push('线程优先供全消求解')
  if (count(memory_kib) && count(resident_bytes)) {
    parts.push(memory_kib === 0 || capacity === 0 ? '跨手缓存已关闭'
      : `缓存估算 ${Math.ceil(resident_bytes / 1024)} / ${memory_kib} KiB`)
  }
  return '<p>探索 · ' + esc(parts.filter(Boolean).join(' · ')) + '</p>' +
    (algorithm === 'dag' ? dagSummary(dag, sampling) : '')
}

function scoreSummary(value: unknown) {
  if (!value || typeof value !== 'object') return ''
  const { reward, position, score, delta } = value as Record<string, unknown>
  if (![reward, position, score].every(Number.isSafeInteger)) return ''
  const terms = delta && typeof delta === 'object' ? Object.entries(delta)
    .filter(([name, n]) => Object.hasOwn(weights, name) && Number.isSafeInteger(n) && n !== 0)
    .map(([name, n]) => `${weights[name]} ${n > 0 ? '+' : ''}${n}`) : []
  const total = `搜索评分 ${score} · 累计动作 ${reward} · 当前局面 ${position}`
  return `<p>${esc(total)}</p>${terms.length ? '<p>末层附加分 · ' + esc(terms.join('、')) + '</p>' : ''}`
}

function strategySummary(info: Record<string, unknown>) {
  const data = info.strategy ?? (info.evaluation as Record<string, unknown> | undefined)?.strategy
  if (!data || typeof data !== 'object') return ''
  const { last, pc } = data as { last?: Record<string, number>; pc?: Record<string, number> }
  const tags: Record<string, string> = { ...strategic, fills: '虚拟填槽次数', surface: '地形差值', ren: '分段连击' }
  const parts = Object.entries(last ?? {}).filter(([k, n]) => Object.hasOwn(tags, k) && Number.isSafeInteger(n) && n)
    .map(([k, n]) => tags[k] + ' ' + n)
  if (pc && pc.candidates > 0) parts.push(`PCF 可执行 ${pc.legal}/${pc.candidates}`)
  return parts.length ? '<p>战术推演 · ' + esc(parts.join('、')) + '</p>' : ''
}

function decisionSummary(v: unknown, action?: string) {
  if (!v || typeof v !== 'object') return ''
  const d = v as Record<string, unknown>
  if (d.adaptive != null) return adaptiveSummary(v, action) || '<p>候选记录不完整或与本手不符，已隐藏对比。</p>'
  if (typeof d.reason !== 'string' || !Number.isSafeInteger(d.candidates) || !Number.isSafeInteger(d.rank)) return ''
  const reasons: Record<string, string> = {
    adaptive: '动态决策', original: '原排序', center: '中央生存', spike: '爆发兜底', visits: '访问量优先',
    visits_fallback: '全险保留访问首位', solvency: '偿付救援', topout: '顶出回退',
    book: '低盘定式', switch: '战术切换', opponent: '敌情加权',
  }
  const modes: Record<string, string> = {
    normal: '常规', rival: '四宽对抗', rush: '抢攻', counter: '对冲', plain: '停止跟图', seed: '种子井',
  }
  const text = [d.action_changed ? '改选首手' : d.changed ? '改选后续' : '保留首手',
    Object.hasOwn(reasons, d.reason) ? reasons[d.reason] : d.reason,
    `原排序第 ${Number(d.rank) + 1} / ${d.candidates} 项`]
  if (Number.isSafeInteger(d.safe)) text.push(`中央安全 ${d.safe} 项`)
  const model = d.model as Record<string, unknown> | undefined
  if (typeof model?.mode === 'string' && Object.hasOwn(modes, model.mode)) text.push(modes[model.mode])
  if (Number.isSafeInteger(model?.attack_posterior)) text.push(`进攻状态估计 ${Number(model?.attack_posterior) / 10}%`)
  return '<p>选招 · ' + esc(text.join(' · ')) + '</p>'
}

function planSummary(info: Record<string, unknown>) {
  const p = info.plan as Record<string, unknown> | undefined
  const a = info.interval as Record<string, unknown> | undefined
  const aims: Record<string, string> = {
    pc: '全消', book: '定式', dig: '下挖', attack: '进攻', chain: '续连', clear: '消行', build: '搭建',
  }
  const lines: string[] = []
  if (p && typeof p.aim === 'string' && Object.hasOwn(aims, p.aim)
      && count(p.target) && count(p.available) && p.target <= p.available
      && Array.isArray(p.steps) && p.steps.length && p.steps.length <= 6
      && p.steps.every(s => typeof s?.piece === 'string' && /^[IJLOSTZ]$/.test(s.piece)
        && count(s.lines) && s.lines <= 4 && typeof s.hold === 'boolean')) {
    const route = p.steps.map(s => `${s.hold ? '换' : ''}${s.piece}${s.lines ? '消' + s.lines : ''}`)
    lines.push(`预判 · ${aims[p.aim]} · ${route.join(' → ')} · 计划连消 ${p.target} 手 / 已见最长 ${p.available} 手`)
  }
  if ((a?.unit === 'beam_parents' || a?.unit === 'search_parents') && count(a.samples) && count(a.work) && count(a.cache_hits)) {
    const rate = typeof a.nps === 'number' && Number.isFinite(a.nps) && a.nps >= 0
      ? ` · ${Math.round(a.nps)} 个父节点/秒` : ''
    lines.push(`实走区间 · ${a.samples} 次搜索 · ${a.cache_hits} 次复用 · ${a.work} 个父节点${rate}`)
  }
  return lines.map(line => '<p>' + esc(line) + '</p>').join('')
}

export function diagnostic(info?: Record<string, unknown>, action?: string) {
  if (!info || !Object.keys(info).length) return ''
  const selected = Array.isArray(info.selected) ? info.selected.map(k =>
    Object.hasOwn(names, k) ? names[k as keyof typeof names] : String(k)) : []
  const reasons: Record<string, string> = {
    exploration: '探索改选', decision: '最终选招', ordinary: '常规选择', deadline: '到达时限', force: '强制战术', prefer_tie: '同分优先',
    no_safe_forced_line: '没有安全的强制路线', no_completed_layer: '没有完成整层搜索',
    no_safe_proof: '没有安全的强制路线', deadline_reserve: '时限内使用保底动作',
    no_surviving_move: '未找到能存活的动作',
  }
  const reason = typeof info.reason === 'string' ? info.reason : ''
  const { opening, pcf } = selectedResources(info)
  const short = [selected.join('、'), opening, pcf && 'PCF 首手', info.fallback === true && '已回退',
    Object.hasOwn(reasons, reason) ? reasons[reason] : reason].filter(Boolean).join(' · ')
  const work = workSummary(info.work)
  const evaluation = scoreSummary(info.evaluation)
  return `${work ? '<p>' + esc(work) + '</p>' : ''}${info.pc_overlap === true ? '<p>全消求解与主搜索重叠</p>' : ''}${explorationSummary(info.exploration)}${continuousSummary(info)}${evaluation}${campaignSummary(info.campaign, info.resources ?? info)}${strategySummary(info)}${decisionSummary(info.decision, action)}${planSummary(info)}<details data-panel="raw"><summary>${esc(short || '本手决策记录')}</summary>
    <p>引擎诊断，单独复验的是落锁与结算。</p><pre>${esc(JSON.stringify(info, null, 2))}</pre></details>`
}

function warnings(config: Match) {
  return config.warnings.map(w => `<p class="match-warning">${esc(w)}</p>`).join('')
}

function row(config: Match, field: Field) {
  const { label, key, choices } = field
  return `<span>${label}</span>` + seats.map((side, i) => {
    const current = value(config, side, key)
    const attrs = `data-key="${side}.${key}" aria-label="P${i + 1} ${label}"`
    if (choices) return `<select ${attrs}>${current == null ? '<option value="">默认</option>' : ''}
      ${choices.map(x => `<option value="${x}" ${x === String(current) ? 'selected' : ''}>${labels[x]}</option>`).join('')}</select>`
    const text = ['opening.allowed', 'strategy.exclude', 'strategy.ren'].includes(key) || vector(key)
    const initial = Array.isArray(current) ? current.join(', ') : String(current ?? '')
    const picker = key === 'opening.allowed' && config.openings?.length ? `<select data-opening="${side}" aria-label="P${i + 1} 追加定式">
      <option value="">＋ 追加定式</option>
      ${config.openings.map(x => `<option value="${esc(x)}">${esc(x)}</option>`).join('')}</select>` : ''
    const min = (key.startsWith('scoring.') || key.startsWith('strategy.')) && !/_(height|cap|depth|limit)$/.test(key) ? -100 : 0
    const bounds = field.range ? `min="${field.range[0]}" max="${field.range[1]}"` : `min="${min}"`
    return `<div><input ${attrs} ${text ? 'type="text" maxlength="1536"' : `type="number" ${bounds} step="1"`}
      value="${esc(initial)}" placeholder="默认">${picker}</div>`
  }).join('')
}

export function parseField(key: string, raw: string): Value {
  if (key === 'strategy.pc_samples' || key === 'strategy.pc_four_line' || /^(exploration|campaign|decision)\./.test(key)) {
    const field = [...plans, ...campaignFields, ...explorationFields, ...adaptiveFields, ...decisionFields].find(f => f.key === key)
    if (field?.range) {
      const [min, max] = field.range
      const n = Number(raw)
      if (!/^\d+$/.test(raw) || n < min || n > max) throw Error(`${field.label}需为 ${min} 到 ${max} 的整数。`)
      return n
    }
    if (!field?.choices?.includes(raw)) {
      if (key.startsWith('strategy.')) throw Error('无效的全消选项。')
      if (key.startsWith('decision.')) throw Error('无效的决策选项。')
      throw Error(key.startsWith('campaign.') ? '无效的战术选项。' : '无效的探索选项。')
    }
    return field.choices === bool ? raw === 'true' : raw
  }
  if (key === 'opening.allowed' || key === 'strategy.exclude') return raw.trim() ? raw.split(/[,，]/).map(x => x.trim()) : []
  if (key === 'strategy.ren') {
    const items = raw.split(/[,，]/).map(x => x.trim())
    if (items.length !== 5 || items.some(x => !/^-?\d+$/.test(x) || Math.abs(Number(x)) > 100)) {
      throw Error('连击需要五个 -100 到 100 的整数。')
    }
    return items.map(Number)
  }
  if (vector(key)) {
    const values = raw.split(/[,，]/).map(x => x.trim())
    if (values.length !== 10 || values.some(x => !/^-?\d+$/.test(x) || Math.abs(Number(x)) > 100)) {
      throw Error('列高和井位权重需要从左到右填写十个 -100 到 100 的整数。')
    }
    return values.map(Number)
  }
  if (key.startsWith('search.') || key.startsWith('scoring.')) return Number(raw)
  if (raw === 'true' || raw === 'false') return raw === 'true'
  if (key.startsWith('strategy.') && key !== 'strategy.pc_order') return Number(raw)
  return raw
}

function edits(root: HTMLElement, base: Match): Overrides {
  const patch: Overrides = {}
  for (const control of root.querySelectorAll<HTMLInputElement | HTMLSelectElement>('[data-key]')) {
    const path = control.dataset.key!
    const [seat, group, prop] = path.split('.')
    const key = group + '.' + prop
    const before = value(base, seat as Side, key)
    if (!control.value && (before == null || !['opening.allowed', 'strategy.exclude'].includes(key))) continue
    const after = parseField(key, control.value)
    if (JSON.stringify(before) !== JSON.stringify(after)) patch[path] = after
  }
  return patch
}

// File names follow the local catalog allowlist. Only the resolver supplies TOML.
export function downloads(config: Match) {
  const files = (config as Match & { portable?: Record<string, unknown> }).portable
  if (!files || !/^[a-f0-9]{64}$/.test(config.digest)) return ''
  const links = []
  for (const [key, label] of [['match', '完整对局'], ['left', 'P1 风格'], ['right', 'P2 风格']]) {
    const text = files[key]
    if (typeof text !== 'string' || !text.length || text.length > 256 * 1024) return ''
    const name = `${config.game.rules}-${key}-${config.digest.slice(0, 12)}.toml`
    links.push(`<a download="${esc(name)}" href="data:application/toml;charset=utf-8,${encodeURIComponent(text)}">${label}</a>`)
  }
  return `<div class="match-downloads">下载 TOML ${links.join(' ')}</div>
    <p class="mode-note">将完整对局放入 <code>config/matches/</code> 后刷新目录。单席风格放入 <code>config/styles/</code>，由同规则的对局引用。</p>`
}

interface Choice {
  game: string
  profile: string
  revision: string
  overrides: Overrides
}

export function editor(root: HTMLElement, game: string, profile: Profile,
  submit: HTMLButtonElement, preview: (request: Choice) => Promise<unknown>) {
  const base = profile.match!
  const all = fields(base)
  const exploration = all.filter(f => f.key.startsWith('exploration.'))
  const decisions = all.filter(f => f.key.startsWith('decision.'))
  const campaign = all.filter(f => f.key.startsWith('campaign.'))
  const list = all.filter(f => !/^(campaign|scoring|strategy|decision|exploration)\./.test(f.key))
  const strategy = all.filter(f => f.key.startsWith('strategy.'))
  const scores = all.filter(f => f.key.startsWith('scoring.'))
  const header = `<div class="match-grid"><span>战术</span>
    <strong>P1 · ${esc(String(base.left.base))}</strong><strong>P2 · ${esc(String(base.right.base))}</strong>
    ${list.slice(0, tactics.length).map(f => row(base, f)).join('')}</div>`
  root.innerHTML = `<p class="match-context">${context(base)}</p>${header}
    ${base.game.context === 'offline' ? '<p class="mode-note">强制仅用于本地离线对战。关闭战术仍按规则结算自然形成的消行。</p>' : ''}
    <details class="match-more"><summary>搜索、定式与对手设置</summary>
      ${bookInfo(base)}
      <p>起始束宽填 0 时使用固定束宽，填正数时逐轮倍增至设定束宽。父节点按整层预扣，各轮共用每手额度。节点上限和时间预算填 0 时仅受对局上限约束。</p>
      <p>定式按名单顺序尝试。清空模板已有的名单时，须同时关闭该席的开局定式。</p>
      <div class="match-grid">${list.slice(tactics.length).map(f => row(base, f)).join('')}</div>
    </details>
    ${exploration.length ? `<details class="match-more"><summary>探索算法与跨手缓存</summary>
      <p>默认仅使用束搜索。叶节点选择只影响共享搜索图（DAG）。跨手缓存按边数和估算内存限制，任一上限填 0 即关闭。</p>
      <p>TETR.IO 两季可用驻留 DAG 并行探索首层。Jstris 的后台探索开关仅适用于原生 TBP。三套规则的本地双席对局均可用空闲线程在落子间扩图，需至少两个线程且不设每手时间和节点上限。</p>
      <div class="match-grid"><span>探索项</span><strong>P1 · 左席</strong><strong>P2 · 右席</strong>${exploration.map(f => row(base, f)).join('')}</div>
    </details>` : ''}
    ${scores.length ? `<details class="match-more"><summary>附加评价权重</summary>
      <p>权重为 −100 到 100 的整数，正数奖励、负数扣分。列高和井位从左到右各填十项，用逗号分隔。高堆耗时按${base.game.rules === 'jstris' ? '首步输入数' : '动作帧数'}计。</p>
      <div class="match-grid"><span>评价项</span><strong>P1 · 左席</strong><strong>P2 · 右席</strong>${scores.map(f => row(base, f)).join('')}</div>
    </details>` : ''}
    ${campaign.length ? `<details class="match-more"><summary>多手战术与中盘堆叠</summary>
      <p>在原束宽内保留不同战术。预留分支填 0 时仅按得分排序。达到危险高度后停止蓄势，优先考虑消行和抵消。权重范围为 0 到 100。</p>
      <div class="match-grid"><span>战术项</span><strong>P1 · 左席</strong><strong>P2 · 右席</strong>${campaign.map(f => row(base, f)).join('')}</div>
    </details>` : ''}
    ${strategy.length ? `<details class="match-more"><summary>全消、定式与连击策略</summary>
      <p>无决策时限时可比较全消多解、估算下一块及推演定式后续（0 至 6 手）。虚拟填槽上限为 0 至 3。五档连击权重用逗号分隔，分别从连续消行 3、5、7、9、11 手起算。</p>
      <div class="match-grid"><span>策略</span><strong>P1 · 左席</strong><strong>P2 · 右席</strong>${strategy.map(f => row(base, f)).join('')}</div>
    </details>` : ''}
    ${decisions.length ? `<details class="match-more"><summary>最终选招与对战决策</summary>
      <p>低盘定式优先要求当前最高列不超过 10 格。中央筛选使用落锁后的剩余来袭，访问量取已完成的搜索分支。</p>
      ${decisions.some(f => f.key === 'decision.adaptive') ? '<p>开启动态决策后，从安全候选中按局面选择。危险线为 4 至 20 行。每席的改选原因和候选分数可在逐手复盘查看。</p>' : ''}
      <p>权重为 0 至 100，填 0 关闭该项。${base.game.visibility === 'both' ? '应对敌方四宽需同时开启对手信息。确认次数为 1 至 32，连击差为 0 至 64。进攻状态为手工模型估计。' : '本局不使用敌方观测。'}</p>
      <div class="match-grid"><span>决策项</span><strong>P1 · 左席</strong><strong>P2 · 右席</strong>${decisions.map(f => row(base, f)).join('')}</div>
    </details>` : ''}
    <section id="match-preview" aria-live="polite"></section>
    <p class="mode-note">校验并预览后可下载整局或单席配置。</p>
    <div class="match-buttons"><button type="button" id="restore">恢复模板</button>
      <button type="button" id="validate">校验并预览</button></div>`
  const output = el('#match-preview', root)
  const check = el<HTMLButtonElement>('#validate', root)
  let version = 0
  let approved: (Choice & { digest: string }) | undefined

  function show(config: Match, overrides: Overrides) {
    const rows = compareSeats(config)
    const diff = rows.filter(r => r.differs)
    approved = { game, profile: profile.id, revision: profile.revision!, overrides, digest: config.digest }
    submit.disabled = false
    output.innerHTML = `<p>引擎已校验 · ${diff.length ? diff.length + ' 项席位差异' : '两席设置相同'}
      · <code>${esc(config.digest.slice(0, 12))}</code></p>${downloads(config)}${diff.length ? table(diff) : ''}${warnings(config)}
      <details class="match-all"><summary>全部生效值与来源</summary>${table(rows)}</details>`
  }

  root.querySelectorAll<HTMLSelectElement>('[data-opening]').forEach(picker => {
    picker.onchange = () => {
      const input = el<HTMLInputElement>('input', picker.parentElement!)
      const chosen = input.value.split(/[,，]/).map(x => x.trim()).filter(Boolean)
      if (picker.value && !chosen.includes(picker.value)) chosen.push(picker.value)
      input.value = chosen.join(', ')
      picker.value = ''
      input.dispatchEvent(new Event('input', { bubbles: true }))
    }
  })
  root.oninput = () => {
    version++
    approved = undefined
    submit.disabled = true
    check.disabled = false
    output.textContent = '设置已修改，请重新校验。'
  }
  el('#restore', root).onclick = () => {
    version++
    check.disabled = false
    root.querySelectorAll<HTMLInputElement | HTMLSelectElement>('[data-key]').forEach(c => {
      if (c instanceof HTMLInputElement) c.value = c.defaultValue
      else c.selectedIndex = Array.from(c.options).findIndex(o => o.defaultSelected)
      if (c instanceof HTMLSelectElement && c.selectedIndex < 0) c.selectedIndex = 0
    })
    show(base, {})
  }
  check.onclick = async () => {
    const id = ++version
    submit.disabled = true
    approved = undefined
    check.disabled = true
    output.textContent = '正在由本地引擎校验…'
    try {
      const overrides = edits(root, base)
      const data = await preview({ game, profile: profile.id, revision: profile.revision!, overrides })
      if (id === version && root.contains(output)) show(readMatch(data, game), overrides)
    } catch (error) {
      if (id === version) output.textContent = error instanceof Error ? error.message : '无法校验配置'
    } finally {
      if (id === version) check.disabled = false
    }
  }
  show(base, {})
  return () => approved
}
