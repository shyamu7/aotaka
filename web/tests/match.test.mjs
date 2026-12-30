import assert from 'node:assert/strict'
import test from 'node:test'
import { archived, compareSeats, diagnostic, downloads, parseField } from '../src/match.ts'
import { readCatalog, readMatch, readReplay, tactics } from '../src/model.ts'
import { describe, eventGroups } from '../src/analysis.ts'

function config() {
  const seat = { base: 'native', tactics: Object.fromEntries(tactics.map(k => [k, 'auto'])),
    search: { width: 24, depth: 5, budget_us: 0 }, opening: { allowed: ['cc-a', 'cc-b'] } }
  return { game: { rules: 'tetrio-s1', context: 'offline', visibility: 'meter' },
    warnings: [], limits: {}, digest: 'abc', left: seat, right: structuredClone(seat) }
}

test('preview separates all six tactics, ranges and zero budgets by seat', () => {
  const m = config()
  assert.equal(compareSeats(m).filter(d => d.differs).length, 0)
  assert.equal(tactics.length, 6)
  for (const k of tactics) m.left.tactics[k] = 'prefer'
  m.left.opening.allowed.reverse()
  m.right.search.budget_us = 5
  const diff = compareSeats(m).filter(x => x.differs)
  assert.equal(diff.length, 8)
  assert.equal(diff.find(d => d.key === 'search.budget_us').left, '0')
  assert.equal(diff.find(d => d.key === 'opening.allowed').right, 'cc-a、cc-b')
  assert.ok(!compareSeats(m).some(d => d.key.startsWith('forecast.')))
  assert.ok(!compareSeats(m).some(d => d.key.startsWith('opponent.')))
  m.game.visibility = 'both'
  assert.ok(compareSeats(m).some(d => d.key === 'opponent.enabled'))
  assert.ok(!compareSeats(m).some(d => d.key === 'opponent.response'))
  m.game.rules = 'tetrio-s2'
  assert.ok(compareSeats(m).some(d => d.key === 'opponent.response'))
  assert.ok(compareSeats(m).some(d => d.key === 'forecast.holes'))
})

test('editor values retain boolean, list and numeric types', () => {
  assert.equal(parseField('pc.allow_midgame', 'false'), false)
  assert.equal(parseField('search.budget_us', '0'), 0)
  assert.equal(parseField('tactics.pc', 'off'), 'off')
  assert.deepEqual(parseField('opening.allowed', 'cc-x, cc-y，cc-z'), ['cc-x', 'cc-y', 'cc-z'])
  assert.deepEqual(parseField('opening.allowed', ''), [])
})

test('catalog, resolver and archived snapshot guard edition and digest', () => {
  const match = config()
  const game = 'tetrio-s1'
  const profile = { id: 'match.s1', name: 'S1', description: '', revision: 'rev', match }
  const data = { version: '1', engine: 'mock', games: [{ id: game, name: 'S1', profiles: [profile] }], runs: [] }
  const run = { game, id: 'run-1', profile: profile.id, digest: match.digest, seed: 42, verified: true,
    created: new Date().toISOString(), durationMs: 55, steps: 0, metrics: {}, result: '', engine: 'mock' }
  assert.deepEqual(readCatalog(data), data)
  assert.equal(readReplay({ run, frames: [], match }).match, match)
  assert.throws(() => readReplay({ run, frames: [], match: { ...match, digest: 'wrong' } }), /摘要/)
  assert.throws(() => readReplay({ run, frames: [] }), /配置/)
  assert.throws(() => readMatch(match, 'tetrio'), /配置/)
  match.left.tactics.pc = 'unknown'
  assert.throws(() => readCatalog(data), /目录/)
  assert.equal(describe(game, 'SLH'), '暂存 · 左移 · 硬降')
})

test('replay filters distinguish a selected opening, a PCF first move and an actual clear', () => {
  const trace = (diagnostic, metrics = {}) => ({ boards: [], action: 'PH', diagnostic, metrics })
  for (const game of ['jstris', 'tetrio-s1', 'tetrio']) {
    const groups = eventGroups(game, [
      trace({ opening: 'cc-mko', selected: [], pc_hint: { source: 'pcf', selected: false } }),
      trace({ opening: 'cc-mko', selected: ['opening'] }),
      trace({ pc_hint: { source: 'pcf', selected: true } }),
      trace(undefined, { 全消: 1 }),
    ])
    assert.deepEqual(groups.get('采用定式'), [1])
    assert.deepEqual(groups.get('PCF 首手'), [2])
    assert.deepEqual(groups.get('全消'), [3])
  }
})

test('archived configuration and per-lock explanation escape text', () => {
  const match = config()
  match.sources = { left: { base: '<script>' }, right: { base: '--set' } }
  assert.match(archived(match), /本次覆盖/)
  match.book = { coldClear: 5, kasugai: 12, sha256: 'c'.repeat(64) }
  assert.match(archived(match), /Cold Clear 5 条 · KasugAI 12 条/)
  assert.throws(() => readMatch({ ...match, book: { ...match.book, coldClear: -1 } }, 'tetrio-s1'), /配置/)
  match.left.base = '<script>'
  match.warnings.push('<script>')
  assert.doesNotMatch(archived(match), /<script>/)
  assert.doesNotMatch(diagnostic({ selected: ['<script>'], reason: '<script>' }), /<script>/)
  assert.match(diagnostic({ selected: ['opening'], opening: 'cc-mko' }), /<summary>开局定式 · cc-mko<\/summary>/)
  assert.doesNotMatch(diagnostic({ selected: [], opening: 'cc-mko' }), /<summary>[^<]*cc-mko/)
  assert.match(diagnostic({ pc_hint: { source: 'pcf', selected: true } }), /<summary>PCF 首手<\/summary>/)
  assert.equal(archived(undefined), '')
  assert.equal(diagnostic(undefined), '')
})

test('widening and expansion quotas compare omitted zeros with native defaults', () => {
  const m = config()
  m.right.search.initial_width = 0
  m.left.search.max_expansions = 0
  assert.deepEqual(compareSeats(m).filter(d => d.differs), [])
  m.right.search.initial_width = parseField('search.initial_width', '4')
  m.left.search.max_expansions = parseField('search.max_expansions', '17')
  const diff = compareSeats(m).filter(d => d.differs)
  assert.deepEqual(diff.map(d => [d.key, d.left, d.right]), [
    ['search.initial_width', '0', '4'], ['search.max_expansions', '17', '0'],
  ])
  m.limits.max_expansions = 17
  m.sources = { left: { 'search.max_expansions': 'limits.max_expansions' }, right: {} }
  assert.match(archived(m), /每席每手最多 17 个父节点/)
  assert.match(archived(m), /对局上限/)
})

test('decision work reports the delivered width and skips missing or malformed counters', () => {
  const work = { width: 2, passes: 2, stop: 'max_expansions', expansions: 11, max_expansions: 12, exhausted: true }
  assert.match(diagnostic({ work }), /交付束宽 2 · 搜索 2 轮 · 父节点预扣 11 \/ 12 · 剩余额度不足一层/)
  assert.doesNotMatch(diagnostic({ work: { ...work, stop: '<script>' } }), /<script>/)
  assert.doesNotMatch(diagnostic({ work: { ...work, passes: true } }), /交付束宽/)
  assert.doesNotMatch(diagnostic({ selected: [] }), /交付束宽/)
})

test('scoring exposes signed ten-column vectors and the selected leaf breakdown', () => {
  const m = config()
  const row = [-2, 0, 0, 0, 0, 0, 0, 0, 0, 4]
  assert.deepEqual(parseField('scoring.columns', row.join('，')), row)
  assert.equal(parseField('scoring.jeopardy', '-3'), -3)
  for (const x of ['0,1', '0,0,0,0,0,0,0,0,0,', '101,0,0,0,0,0,0,0,0,0']) {
    assert.throws(() => parseField('scoring.well', x), /十个/)
  }
  m.left.scoring = { columns: row }
  m.right.scoring = { columns: row.toReversed() }
  assert.ok(compareSeats(m).some(d => d.key === 'scoring.columns' && d.differs))
  const html = diagnostic({ evaluation: { reward: 14, position: -19, score: -5, delta: { tetris_wait: -7, floor: 0 } } })
  assert.match(html, /搜索评分 -5 · 累计动作 14 · 当前局面 -19/)
  assert.match(html, /末层附加分 · 四消等待 -7/)
  assert.doesNotMatch(diagnostic({ evaluation: { score: '<img>' } }), /<img>/)
})

test('tactical options preserve lists, signed REN tiers and PC diagnostics', () => {
  assert.equal(parseField('strategy.pc_order', 'attack'), 'attack')
  for (const key of ['strategy.pc_overlap', 'strategy.pc_expectimax', 'decision.last_stand',
    'exploration.persistent', 'exploration.background']) {
    assert.equal(parseField(key, 'true'), true)
  }
  for (const key of ['decision.prediction', 'campaign.donation', 'campaign.finisher']) {
    assert.equal(parseField(key, '9'), 9)
    assert.throws(() => parseField(key, '101'))
  }
  assert.equal(parseField('strategy.bag_slots', 'false'), false)
  assert.equal(parseField('strategy.early_fire', '-13'), -13)
  assert.deepEqual(parseField('strategy.exclude', 'ka-kuromitsu:1巡目'), ['ka-kuromitsu:1巡目'])
  assert.deepEqual(parseField('strategy.exclude', ''), [])
  assert.deepEqual(parseField('strategy.ren', '1,2，3,5,8'), [1,2,3,5,8])
  for (const raw of ['1,2', '1,2,,4,5', '1,2,3,4,101']) assert.throws(() => parseField('strategy.ren', raw))
  const strategy = { last: { bridge: 16, early_fire: -4 }, pc: { legal: 2, candidates: 4 } }
  for (const v of [{strategy}, {evaluation:{strategy}}]) {
    assert.match(diagnostic(v), /旋消后接 TSD 16、四宽提前开火 -4、PCF 可执行 2\/4/)
  }
})

test('decision settings retain typed values and present the actual safety decision', () => {
  assert.equal(parseField('decision.after_pc', 'no_rival'), 'no_rival')
  assert.equal(parseField('decision.safety', 'visits'), 'visits')
  assert.equal(parseField('decision.confirmations', '3'), 3)
  assert.equal(parseField('decision.topout', 'false'), false)
  const match = config()
  match.game.rules = 'tetrio-s2'
  match.game.visibility = 'both'
  match.left = { ...match.left, decision: { safety: 'center', solvency: true } }
  match.right = { ...match.right, decision: { safety: 'visits', solvency: false } }
  assert.ok(compareSeats(match).some(x => x.key === 'decision.solvency' && x.differs))
  match.game.rules = 'tetrio-s1'
  assert.ok(!compareSeats(match).some(x => x.key === 'decision.solvency'))
  const decision = { rank: 1, candidates: 4, changed: true, action_changed: true, reason: 'solvency',
    model: {mode: 'rush', attack_posterior: 238} }
  assert.match(diagnostic({decision}), /改选首手 · 偿付救援 · 原排序第 2 \/ 4 项 · 抢攻 · 进攻状态估计 23.8%/)
  assert.doesNotMatch(diagnostic({decision:{...decision,model:{attack_posterior:null}}}), /进攻状态估计/)
  assert.doesNotMatch(diagnostic({decision:{...decision,reason:'<svg>'}}), /<svg>/)
})

test('diagnostic separates predicted clears, observed branches and work since confirmation', () => {
  const plan = { aim: 'dig', target: 1, available: 3, steps: [
    { piece: 'T', hold: false, lines: 1 }, { piece: 'I', hold: true, lines: 0 }] }
  const interval = { unit: 'beam_parents', samples: 2, cache_hits: 1, work: 17, nps: null }
  const html = diagnostic({ plan, interval })
  assert.match(html, /预判 · 下挖 · T消1 → 换I · 计划连消 1 手 \/ 已见最长 3 手/)
  assert.match(html, /实走区间 · 2 次搜索 · 1 次复用 · 17 个父节点/)
  assert.doesNotMatch(html, /父节点\/秒/)
  assert.match(diagnostic({ interval: { ...interval, nps: 11.8 } }), /12 个父节点\/秒/)
  plan.steps[0].piece = '<script>'
  assert.doesNotMatch(diagnostic({ plan }), /预判 ·|<script>/)
  assert.doesNotMatch(diagnostic({ plan: null }), /预判 ·|实走区间/)
})

test('exploration edits are typed, bounded and hidden on old snapshots', () => {
  for (const algorithm of ['beam', 'graph', 'multi', 'puct', 'dag', 'auto']) {
    assert.equal(parseField('exploration.algorithm', algorithm), algorithm)
  }
  for (const mode of ['weighted', 'ranked', 'best']) {
    assert.equal(parseField('exploration.sampling', mode), mode)
  }
  assert.equal(parseField('exploration.memory_kib', '0'), 0)
  assert.equal(parseField('exploration.memory_kib', '262144'), 262144)
  assert.equal(parseField('exploration.adaptive', 'false'), false)
  assert.equal(parseField('exploration.capacity', '0'), 0)
  assert.equal(parseField('exploration.share', '80'), 80)
  for (const [key, raw] of [['width', ''], ['width', '65'], ['horizon', '0'], ['branches', '1.5'],
    ['expansions', '4097'], ['simulations', '8193'], ['share', '81'], ['capacity', '-1'],
    ['algorithm', 'bad'], ['adaptive', '1'], ['background', '1'], ['sampling', 'unknown'],
    ['memory_kib', '-1'], ['memory_kib', '262145'], ['memory_kib', '1.2']]) {
    assert.throws(() => parseField('exploration.' + key, raw))
  }
  const m = config()
  assert.doesNotMatch(archived(m), /探索算法/)
  m.left.exploration = { algorithm: 'graph', capacity: 0 }
  m.right.exploration = { algorithm: 'beam', capacity: 4096 }
  const diff = compareSeats(m).filter(d => d.differs)
  assert.equal(diff.length, 2)
  assert.equal(diff[0].left, '搜索图')
  assert.equal(diff[0].right, '仅束搜索')
  assert.equal(diff[1].left, '0')
  assert.match(archived(m), /探索算法/)
  assert.doesNotMatch(archived(m), /DAG 叶节点|缓存上限/)
  m.left.exploration = { algorithm: 'dag', sampling: 'ranked', memory_kib: 0 }
  m.right.exploration = { algorithm: 'dag', sampling: 'weighted', memory_kib: 32768 }
  assert.deepEqual(compareSeats(m).filter(d => d.differs).map(d => [d.left, d.right]),
    [['按排名采样', '加权采样'], ['0', '32768']])
  assert.match(archived(m), /DAG 叶节点/)
})

test('DAG summaries validate selection and memory diagnostics independently', () => {
  const dag = { nodes: 30, shared: 5, backups: 19, reused: 4, draws: 9, owners: 2, migrations: 1 }
  const report = { algorithm: 'dag', expansions: 8, hits: 2, rerooted: true, branches: 1, simulations: 0,
    command: 'PH', applied: false, stop: 'complete', sampling: 'ranked', memory_kib: 8192, resident_bytes: 1025, dag }
  const render = change => diagnostic({ exploration: { ...report, ...change } })
  assert.match(render(), /共享搜索图（DAG）.*缓存估算 2 \/ 8192 KiB/)
  assert.match(render(), /共享图 · 按排名采样 · 选择 9 次 · 30 个节点 · 共享 5 个 · 复用 4 个 · 回传 19 次 · 2 个归属线程 · 迁移 1 次/)
  assert.match(render({ memory_kib: 0, resident_bytes: 0 }), /跨手缓存已关闭/)
  assert.match(render({ capacity: 0, resident_bytes: 0 }), /跨手缓存已关闭/)
  assert.doesNotMatch(render({ resident_bytes: -1 }), /缓存估算/)
  assert.doesNotMatch(render({ sampling: '<b>' }), /共享图 ·|<b>/)
  assert.doesNotMatch(render({ dag: { ...dag, owners: '<svg>' } }), /共享图 ·|<svg>/)
  assert.doesNotMatch(render({ algorithm: 'puct' }), /共享图 ·/)
})

test('exploration diagnostics distinguish proposals, applied choices and reuse', () => {
  const report = { algorithm: 'puct', expansions: 6, hits: 2, rerooted: true, branches: 3, simulations: 12,
    command: 'PH', applied: true, stop: 'complete' }
  const render = change => diagnostic({ exploration: { ...report, ...change } })
  assert.match(render(), /探索 · PUCT · 展开 6 个节点 · 命中 2 次 · 沿用上手子图 · 3 条块序 · 模拟 12 次 · 已采纳 PH · 探索完成/)
  assert.match(render({ algorithm: 'multi', sampled: true }), /已使用推测块/)
  assert.match(render({ algorithm: 'multi', sampled: false }), /仅走到可见块/)
  assert.match(diagnostic({ interval: { unit: 'search_parents', samples: 2, cache_hits: 0, work: 9 } }), /9 个父节点/)
  assert.match(render({ stop: 'deadline_or_cancel' }), /到达时限或取消/)
  assert.match(render({ stop: 'expansions' }), /达到探索展开上限/)
  assert.match(render({ applied: false }), /未采纳 PH/)
  assert.match(render({ applied: false, command: null }), /无建议/)
  assert.doesNotMatch(render({ rerooted: false, simulations: 0 }), /沿用上手子图|模拟 0 次/)
  assert.doesNotMatch(render({ command: '<svg>', stop: '<script>' }), /<svg>|<script>/)
  for (const change of [{ applied: 1 }, { hits: -1 }, { expansions: null }, { algorithm: 'unknown' }]) {
    assert.doesNotMatch(render(change), /探索 ·/)
  }
})

test('campaign fields advertised at zero remain editable', () => {
  const m = config()
  m.left.campaign = { donation: 0, finisher: 0 }
  m.right.campaign = { donation: 0, finisher: 4 }
  const controls = compareSeats(m).filter(f => f.key.startsWith('campaign.'))
  assert.deepEqual(controls.map(f => f.key), ['campaign.donation', 'campaign.finisher'])
  assert.deepEqual(controls.map(f => f.differs), [false, true])
  assert.equal(parseField('campaign.finisher', '0'), 0)
})

test('campaign controls respect snapshot capabilities and validated step data', () => {
  const m = config()
  assert.equal(compareSeats(m).some(f => f.key.startsWith('campaign.')), false)
  m.left.campaign = { enabled: true, reserve: 3 }
  m.right.campaign = { enabled: false, reserve: 3 }
  assert.equal(compareSeats(m).filter(f => f.key.startsWith('campaign.') && f.differs).length, 1)
  assert.equal(parseField('campaign.enabled', 'false'), false)
  assert.equal(parseField('campaign.stacking', 'seven_two'), 'seven_two')
  assert.throws(() => parseField('campaign.stacking', 'six'))
  for (const key of ['ren_cut', 'ren_weak', 'spin_depth', 'spike_min']) {
    assert.equal(parseField('campaign.' + key, '2'), 2)
    assert.throws(() => parseField('campaign.' + key, '101'))
  }
  assert.equal(parseField('campaign.danger', '15'), 15)
  for (const [key, n] of [['max_age', '33'], ['reserve', '-1'], ['shape', '1.5'], ['danger', '3']]) {
    assert.throws(() => parseField('campaign.' + key, n))
  }
  const first = { kind: 'spin', change: 'converted', age: 1, formation: '6-3', pattern: 'neo', sent: 2, cancelled: 1 }
  const rendered = diagnostic({ campaign: { first, line: [first, { kind: 'burst' }], alternatives: [{kind:'<bad>'}], resume: 'confirmed' } })
  for (const s of ['承接上手', 'Neo', '6-3 堆叠', '2 爆发', '预计抵消 1']) assert.ok(rendered.includes(s))
  assert.match(diagnostic({ campaign: { first, reset: 'meter' } }), /来袭变化/)
  const pc = diagnostic({ campaign: { first }, resources: { pc_parallel: true, pc_reset: {
    two_line_hits: 3, two_line_total: 5, dpc_hits: 9, dpc_total: 4, next_pc_ready: true, boundary: { states: 42 },
  } } })
  assert.match(pc, /全消并行搜索 · 二行全消 覆盖 3\/5 · 已预求下一轮全消 · 续局估值 42 种供给/)
  assert.doesNotMatch(pc, /DPC 覆盖/)
  const report = (sample) => diagnostic({ campaign: { first, ...sample } })
  assert.match(report({ first: { ...first, target: 0, target_formation: '9-0', can_continue: true, ren_cost: 12 } }), /目标 9-0 · 第 1 列 · 可续却断连 −12/)
  assert.match(report({ ren_coverage: { possible: 7, hits: 5 } }), /末端续连 5\/7/)
  assert.doesNotMatch(report({ ren_coverage: { possible: 7, hits: 8 } }), /末端续连/)
  assert.match(report({ witness: [{ chain_delta: 4, ren_delta: -1 }] }), /连击 边际贡献 -1 · B2B 边际贡献 \+4/)
  assert.doesNotMatch(report({ witness: [{ chain_delta: '<img>' }] }), /边际贡献|<img>/)
  assert.ok(!rendered.includes('<bad>'))
  assert.ok(!diagnostic({ campaign: { first: {kind:'constructor',age:1} } }).includes('class="campaign"'))
})

test('adaptive options follow recorded engine defaults, source and visibility', () => {
  const m = config()
  m.left.decision = { safety: 'center' }
  assert.ok(!compareSeats(m).some(r => r.key === 'decision.adaptive'))
  m.left.decision = { adaptive: true, position: 7, danger: 4, scouting: 8 }
  m.right.decision = { adaptive: false, position: 3, danger: 15, scouting: 4 }
  m.sources = { left: { 'decision.position': '--set' }, right: {} }
  assert.ok(!compareSeats(m).some(r => r.key === 'decision.scouting'))
  assert.equal(compareSeats(m).find(r => r.key === 'decision.position').origins[0], '--set')
  m.game.visibility = 'both'
  assert.ok(compareSeats(m).some(r => r.key === 'decision.scouting' && r.differs))
  assert.equal(parseField('decision.adaptive', 'false'), false)
  assert.equal(parseField('decision.danger', '20'), 20)
  for (const field of ['position', 'offense', 'relief', 'tempo', 'horizon', 'reserve', 'scouting']) {
    for (const raw of ['0', '100']) assert.equal(parseField('decision.' + field, raw), Number(raw))
    for (const raw of ['-1', '101', '1.5', 'true']) assert.throws(() => parseField('decision.' + field, raw))
  }
  for (const [key, raw] of [['adaptive', '1'], ['danger', '3'], ['danger', '21'], ['confirmations', '33'], ['ren_gap', '65']]) {
    assert.throws(() => parseField('decision.' + key, raw))
  }
})

function rerank(sameRoot = false) {
  const original = { rank: 0, root: 2, kind: 'opening', input: 'PLH', score: 150, total: 142, selected: false,
    eligible: false, veto: 'solvency', relief: -8, sent: 2, ren_delta: -1, depth: 2 }
  const chosen = { ...original, rank: 3, root: sameRoot ? 2 : 7, kind: 'dig', score: 80, total: 105,
    selected: true, eligible: true, veto: null, relief: 25, sent: 0, dug: 3 }
  return { reason: 'adaptive', changed: true, action_changed: !sameRoot, candidates: 6, rank: 3,
    adaptive: { mode: 'survival', origin: 'exploration', reason: 'solvency', rows: [original, chosen],
      enemy: { style: 'fast', samples: 3, pps_milli: 3250, pressure: 7, exposure: 4, confidence: 600 } } }
}

test('candidate table explains a lower-scoring rescue and separates later plan changes', () => {
  const decision = rerank()
  const html = diagnostic({ decision })
  for (const s of ['保命 · 改选首手', '偿付不足', '第 1 项 定式 142 分 → 第 4 项 挖掘 105 分',
    '公开敌情估计 · 快攻 · 3 次观测 · 观测权重 60% · 3.25 PPS', '候选对比 · 展示 2 / 6 项',
    '首选来源 · 探索改选', '首手输入', 'PLH', '首手净送出', '连击增量', '筛选', '选用', '+25', 'data-panel="raw"']) assert.ok(html.includes(s), s)
  assert.doesNotMatch(html, /防守多/)
  const trace = d => ({ boards: [], action: 'PLH', metrics: {}, diagnostic: { decision: d } })
  assert.match(diagnostic({ decision }, 'SH'), /已隐藏对比/)
  assert.doesNotMatch(diagnostic({ decision }, 'SH'), /候选对比/)
  assert.ok(!eventGroups('jstris', [{ ...trace(decision), action: 'SH' }]).has('改选首手'))
  for (const game of ['jstris', 'tetrio-s1', 'tetrio']) {
    const groups = eventGroups(game, [trace(decision), trace(rerank(true)), trace(undefined)])
    assert.deepEqual(groups.get('改选首手'), [0])
    assert.deepEqual(groups.get('改选后续'), [1])
  }
  const a = decision.adaptive
  a.rows.push({ ...a.rows[0], rank: 5, input: 'SSSSS....H', veto: 'priority' })
  assert.match(diagnostic({ decision }), /SS×4\.×4H/)
  assert.match(diagnostic({ decision }), /原排序优先/)
  a.enemy = null
  a.reason = 'score'
  Object.assign(a.rows[0], { eligible: true, veto: null, total: 60, score: 68 })
  const replacement = diagnostic({ decision })
  assert.match(replacement, /综合评分/)
  assert.match(replacement, /防守多 33 分/)
  assert.doesNotMatch(replacement, /公开敌情估计|PPS/)
})

test('inconsistent rankings and untrusted labels never become candidate evidence', () => {
  for (const mutate of [
    a => { a.mode = 'constructor' }, a => { a.reason = '<img>' }, a => { a.rows[0].kind = '<img>' },
    a => { a.rows[0].veto = 'prototype' }, a => { a.rows[1].rank = 0 }, a => { a.rows[1].selected = false },
    a => { a.rows[1].total = 1.5 }, a => { a.rows[1].root = 2 }, a => { a.rows = [...a.rows, {}, {}, {}] },
  ]) {
    const decision = rerank()
    mutate(decision.adaptive)
    assert.doesNotMatch(diagnostic({ decision }), /候选对比|<img>/)
  }
  const decision = rerank()
  decision.adaptive.enemy.confidence = 1001
  decision.adaptive.rows[1].dug = '<svg>'
  assert.doesNotMatch(diagnostic({ decision }), /公开敌情估计|<svg>/)
})

test('portable links preserve TOML bytes and accept only a complete validated bundle', () => {
  const m = config()
  m.digest = 'f'.repeat(64)
  assert.equal(downloads(m), '')
  m.portable = { match: 'kind = "match"\n# <body onload="alert(1)">', left: '全消' }
  assert.equal(downloads(m), '')
  m.portable.right = 'P2'
  const markup = downloads(m)
  assert.doesNotMatch(markup, /<body/)
  const links = Array.from(markup.matchAll(/download="([^"]+)" href="data:application\/toml;charset=utf-8,([^"]+)"/g))
  assert.deepEqual(links.map(m => m[1]), ['match', 'left', 'right'].map(key => `tetrio-s1-${key}-ffffffffffff.toml`))
  assert.deepEqual(links.map(m => decodeURIComponent(m[2])), Object.values(m.portable))
  m.portable.match = 'x'.repeat(256 * 1024 + 1)
  assert.equal(downloads(m), '')
})

test('continuous settings and diagnostics distinguish sampled PC from proof', () => {
  assert.equal(parseField('exploration.ponder', 'true'), true)
  assert.equal(parseField('strategy.pc_four_line', 'false'), false)
  assert.equal(parseField('strategy.pc_samples', '5040'), 5040)
  assert.throws(() => parseField('strategy.pc_samples', '5041'))
  assert.throws(() => parseField('exploration.ponder_expansions', '0'))
  assert.equal(parseField('exploration.ponder_expansions', '65536'), 65536)
  for (const key of ['conditioning', 'condition_term1', 'condition_term2', 'condition_attack', 'condition_terrain']) {
    assert.equal(parseField('decision.' + key, '12'), 12)
    assert.throws(() => parseField('decision.' + key, '101'))
  }
  const plan = { locks: 10, outcomes: 840, samples: 12, hits: 8, nodes: 148, dpc_hits: 3, selected: false, conditional: true }
  const report = diagnostic({ resources: { four_line: plan }, exploration: { ponder: {
    status: 'started', limit: 256, previous: { expansions: 81, reused: true, confirmed: true },
  } }, decision: { conditioning: {
    strength: 10, signals: [400, -200], weights: [10, 10, 10, 10], active: true,
    reward: { attack: 510, terrain: 190 },
    rows: [{ input: '<img>', basis: [100, 200, 100, 200], base: -5, delta: 6, score: 1 }],
  } } })
  assert.match(report, /采样命中 8\/12/)
  assert.match(report, /供给总数 840/)
  assert.match(report, /已复用/)
  assert.match(report, /-5 \+ 6 = 1/)
  assert.doesNotMatch(report, /<img>/)
  assert.match(diagnostic({ four_line: plan }), /随新块重算/)
  assert.match(diagnostic({ four_line: { ...plan, samples: 840 } }), /全部补全命中 8\/840/)
  assert.doesNotMatch(diagnostic({ four_line: { ...plan, hits: 99 } }), /采样命中/)
})
