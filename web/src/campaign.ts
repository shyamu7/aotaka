import { escape as esc } from './model.ts'

const names: Record<string, string> = {
  pc: '全消', opening: '定式', four_wide: '四宽', ren: '连击', spin: '旋消',
  surge: 'Surge 释放', chain: 'B2B', burst: '爆发', dig: '挖掘', counter: '反击',
  survival: '保命', stack: '堆叠',
}
const changes: Record<string, string> = {
  start: '起手', continue: '延续', switch: '切换', interrupted: '打断', expired: '到期',
  converted: '转型', completed: '完成',
}
const patterns: Record<string, string> = {
  fin: 'Fin', neo: 'Neo', iso: 'Iso', stsd: 'STSD', imperial_cross: 'Imperial Cross',
  fractal: 'Fractal', triple_double: 'Triple Double', tss: 'TSS', tsd: 'TSD',
  tst: 'TST', mini: 'Mini', all_mini: '非 T 旋', donation: '捐赠机会',
}
const finishes: Record<string, string> = {
  high_surge: '高收益 Surge', low_ren: '低收益连击', setup_tsd: '铺垫转 T 旋双消',
  ren_b2b: '连击转 B2B', long_or_defensive: '长连或防守连击',
}
const resets: Record<string, string> = {
  cadence: '出块节奏改变', rotations: '旋转规则改变', board: '场地改变',
  hold_or_chain: '暂存或连锁改变', preview: '预览改变', bag: '余袋改变', meter: '来袭变化',
  fresh: '新计划', unconfirmed: '未确认', policy_changed: '配置改变', input_changed: '操作变化',
  clock_changed: '时钟改变', supply_changed: '队列变化', field_changed: '场地改变',
  chain_changed: '连击状态变化', incoming_changed: '来袭变化',
}
function label(names: Record<string, string>, value: unknown) {
  return typeof value === 'string' && Object.hasOwn(names, value) ? names[value] : ''
}
type Row = Record<string, unknown>
function record(x: unknown): x is Row {
  return x != null && typeof x === 'object' && !Array.isArray(x)
}
export function campaignKind(kind: unknown) {
  return label(names, kind)
}
function steps(x: unknown) {
  return Array.isArray(x) ? x.slice(0, 6).filter(record).map(p => campaignKind(p.kind)).filter(Boolean) : []
}
function count(x: unknown): x is number {
  return typeof x === 'number' && Number.isSafeInteger(x) && x >= 0
}

// Advisory predictions are displayed separately from actual replay statistics.
export function campaignSummary(data: unknown, resources?: unknown) {
  if (!record(data) || !record(data.first)) return ''
  const p = data.first
  const name = campaignKind(p.kind)
  if (!name || !count(p.age) || !p.age || p.age > 32) return ''
  const reason = data.resumed === true || data.resume === 'confirmed' ? '承接上手'
    : label(resets, data.resume ?? data.reset) || (data.reset ? '已重算' : '')
  const line = steps(data.line)
  const alternatives = [...new Set(steps(data.alternatives))]
  const status = [reason, label(changes, p.change), '第 ' + p.age + ' 手'].filter(Boolean)
  const detail = [label(patterns, p.pattern)]
  const setup = p.donation_plan
  if (record(setup) && typeof setup.feeder === 'string' && /^[IJLOSTZ]$/.test(setup.feeder) &&
      count(setup.spins) && count(setup.lines)) {
    detail.push(`预计用 ${setup.feeder} 构造 ${setup.spins} 次旋消，共 ${setup.lines} 行`)
  }
  const end = p.ren_finish
  if (record(end) && Number.isSafeInteger(end.recovery)) {
    const name = label({ parry: '抵消', release: '释放', bridge: '桥接', convert: '转火',
      unconverted: '未转火', exit: '退出' }, end.kind)
    if (name) detail.push('连击收尾 · ' + name + ' · 恢复分 ' + end.recovery)
  }
  if (typeof p.formation === 'string' && /^[5-9]-[0-4]$/.test(p.formation)) detail.push(p.formation + ' 堆叠')
  if (count(p.target) && p.target < 10 && typeof p.target_formation === 'string' && ['9-0', '6-3', '7-2'].includes(p.target_formation)) {
    detail.push('目标 ' + p.target_formation + ' · 第 ' + (p.target + 1) + ' 列')
  }
  if (p.exclusive === true) detail.push('全消独立计分')
  if (p.burst === true && count(p.spike)) detail.push('连续净送出 ' + p.spike + ' 行')
  if (count(p.ren_cost) && p.ren_cost) detail.push((p.can_continue === true ? '可续却断连' : '弱连结束') + ' −' + p.ren_cost)
  if (count(p.spin_run) && p.spin_run > 1) detail.push('连续完整 T 旋 ' + p.spin_run + ' 次')
  if (count(p.projected_spins) && p.projected_spins) detail.push('预计可填 ' + p.projected_spins + ' 个 T 槽')
  if (count(p.channel) && p.channel <= 6) detail.push('四宽第 ' + (p.channel + 1) + '–' + (p.channel + 4) + ' 列')
  if (count(p.potential) && p.potential) detail.push('构型潜力 ' + p.potential)
  if (count(p.dug) && p.dug) detail.push('挖掘 ' + p.dug)
  if (count(p.cancelled) && count(p.sent)) detail.push('预计抵消 ' + p.cancelled + ' · 送出 ' + p.sent)
  if (count(p.released) && p.released) detail.push('释放 ' + p.released)
  if (record(resources)) {
    if (resources.pc_parallel === true) detail.push('全消并行搜索')
    const estimate = resources.pc_reset
    if (record(estimate)) {
      for (const [title, hits, total] of [
        ['二行全消', estimate.two_line_hits, estimate.two_line_total],
        ['DPC', estimate.dpc_hits, estimate.dpc_total],
      ]) {
        if (count(total) && total && count(hits) && hits <= total) detail.push(title + ' 覆盖 ' + hits + '/' + total)
      }
      const future = estimate.expectation
      if (record(future) && count(future.outcomes) && future.outcomes && count(future.hits) &&
          future.hits <= future.outcomes && count(future.units)) {
        detail.push(`二行硬降后续命中 ${future.hits}/${future.outcomes} · 两轮期望 ${(future.units / (5040 * 5040)).toFixed(3)} 次`)
      }
      if (estimate.next_pc_ready === true) detail.push('已预求下一轮全消')
      if (record(estimate.boundary) && count(estimate.boundary.states) && estimate.boundary.states) {
        detail.push('续局估值 ' + estimate.boundary.states + ' 种供给')
      }
    }
  }
  const ren = data.ren_coverage
  if (record(ren) && count(ren.possible) && ren.possible && count(ren.hits) && ren.hits <= ren.possible) {
    detail.push('路线末端续连 ' + ren.hits + '/' + ren.possible)
  }
  if (record(data.next) && data.next.known === true) {
    if (count(data.next.spin_lines) && data.next.spin_lines) detail.push('下一手可旋消 ' + data.next.spin_lines + ' 行')
    if (count(data.next.relief) && data.next.relief) detail.push('下一手可缓解 ' + data.next.relief + ' 行')
  }
  const lock = Array.isArray(data.witness) ? data.witness[0] : undefined
  if (record(lock)) {
    const finish = label(finishes, lock.conversion)
    if (finish && typeof lock.conversion_gain === 'number' && Number.isSafeInteger(lock.conversion_gain)) {
      detail.push(finish + ' 评分 ' + (lock.conversion_gain > 0 ? '+' : '') + lock.conversion_gain)
    }
    if (lock.converted === true) detail.push('接成完整 T 旋双消')
    if (count(lock.mature) && lock.mature) detail.push('到期来袭 ' + lock.mature)
    for (const [key, name] of [['ren_delta', '连击'], ['chain_delta', 'B2B']]) {
      const delta = lock[key]
      if (typeof delta === 'number' && Number.isSafeInteger(delta) && delta && Math.abs(delta) <= 40) {
        detail.push(name + ' 边际贡献 ' + (delta > 0 ? '+' : '') + delta)
      }
    }
  }
  return '<section class="campaign"><header><strong>' + name + '</strong><span>' + status.join(' · ') + '</span></header>'
    + (line.length > 1 && line[0] === name ? '<ol aria-label="战术预判">' + line.map((s, i) => '<li>' + (i + 1) + ' ' + s + '</li>').join('') + '</ol>' : '')
    + '<p>' + esc(detail.filter(Boolean).join(' · ')) + '</p>'
    + (alternatives.length ? '<p>其他路线终点 · ' + alternatives.join('、') + '</p>' : '') + '</section>'
}
