// Render the exact candidates the engine compared. In particular a vetoed
// route's score can exceed the winner's, and rank is the pre-decision order.
import { escape as esc } from './model.ts'
import { campaignKind } from './campaign.ts'

const modes = {
  survival: '保命', counter: '反击', finish: '追击', rush: '抢攻',
  defend: '防守', build: '蓄势', balance: '均衡',
}
const vetoes = {
  last_stand: '全候选越线反击',
  topout: '顶出风险', solvency: '偿付不足', center: '中央过高', risk: '风险较高',
  priority: '原排序优先', forced: '强制战术', book: '定式优先', switch: '战术切换', visits: '访问量',
}
const reasons = { ...vetoes, score: '综合评分', stable: '维持排序' }
const origins = {
  ordinary: '常规搜索', exploration: '探索改选', force: '强制战术', prefer_tie: '同分优先',
  deadline: '时限内选招', no_safe_forced_line: '无安全强制路线',
}
const styles = { wide: '四宽', chain: '连锁', fast: '快攻', dig: '挖掘', balanced: '均衡', unknown: '待观察' }
const terms = {
  position: '地形', offense: '进攻', relief: '防守', tempo: '操作成本',
  horizon: '后续收益', reserve: '连锁储备', scouting: '对手特征',
}
const facts = {
  prediction: '其中对手预测分',
  root: '首手编号', depth: '路线手数', visits: '访问量', inputs: '首手操作数', timing_ms: '耗时估计（毫秒）',
  center: '中央压力', risk: '首手风险', tail_risk: '后续风险', solvency: '偿付余量', pending: '剩余来袭',
  slots: '潜在 T 槽行数', raw: '原始攻击', ren: '连击',
  due: '到期来袭', cancelled: '首手抵消', sent: '首手净送出', dug: '挖掘',
  ren_delta: '连击增量', chain_delta: 'B2B 增量', released: '释放', bank: '储备',
  future_sent: '后续净送出', future_cancelled: '后续抵消', future_rise: '后续涨入',
}

type Row = Record<string, unknown>
type Route = Row & { rank: number; root: number; selected: boolean; total: number; score: number }
function record(x: unknown): x is Row {
  return x != null && typeof x === 'object' && !Array.isArray(x)
}
function count(x: unknown): x is number {
  return typeof x === 'number' && Number.isSafeInteger(x) && x >= 0
}
function label(map: Record<string, string>, key: unknown) {
  return typeof key === 'string' && Object.hasOwn(map, key) ? map[key] : ''
}
function kind(r: Route) {
  return r.kind === 'normal' ? '常规' : campaignKind(r.kind)
}
function route(r: unknown): r is Route {
  return record(r) && count(r.rank) && count(r.root) && Number.isSafeInteger(r.total) &&
    Number.isSafeInteger(r.score) && typeof r.selected === 'boolean' &&
    (r.eligible === true ? r.veto == null : r.eligible === false && !r.selected && !!label(vetoes, r.veto))
}

function read(v: unknown, action?: string) {
  if (!record(v) || !record(v.adaptive) || !count(v.candidates) || !count(v.rank)) return
  const a = v.adaptive
  const mode = label(modes, a.mode)
  const reason = label(reasons, a.reason)
  const rows = a.rows
  const countAll = v.candidates
  if (!mode || !reason || !Array.isArray(rows) || !rows.length || rows.length > 4 ||
      !rows.every(route) || rows.some(r => r.rank >= countAll || !kind(r)) ||
      new Set(rows.map(r => r.rank)).size !== rows.length) return
  const first = rows.find(r => r.rank === 0)
  const picked = rows.filter(r => r.selected)
  if (!first || picked.length !== 1 || picked[0].rank !== v.rank) return
  const chosen = picked[0]
  if (action && chosen.input != null && chosen.input !== action) return
  const changed = first.root !== chosen.root
  if (v.action_changed !== changed || v.changed !== (chosen.rank !== 0)) return
  return { mode, reason, first, chosen, rows, countAll, changed, enemy: a.enemy, origin: label(origins, a.origin) }
}

export function decisionEvent(v: unknown, action?: string) {
  const d = read(v, action)
  if (!d || d.chosen === d.first) return
  return d.changed ? '改选首手' : '改选后续'
}

function opponent(e: unknown) {
  if (!record(e) || !count(e.samples) || !label(styles, e.style) ||
      !count(e.confidence) || e.confidence > 1000) return ''
  const traits = [label(styles, e.style), e.samples + ' 次观测', '观测权重 ' + e.confidence / 10 + '%']
  if (typeof e.headroom === 'number' && Number.isSafeInteger(e.headroom)) traits.push('余量 ' + e.headroom + ' 行')
  if (count(e.charge)) traits.push('蓄力 ' + e.charge)
  if (count(e.pps_milli)) traits.push((e.pps_milli / 1000).toFixed(2) + ' PPS')
  if (count(e.next_clear_permille)) traits.push('下手消行估计 ' + e.next_clear_permille / 10 + '%')
  if (count(e.repeat_clear_permille)) traits.push('连续消行估计 ' + e.repeat_clear_permille / 10 + '%')
  if (count(e.interval_ms)) traits.push('估计间隔 ' + e.interval_ms + ' 毫秒')
  if (count(e.pressure)) traits.push('压力 ' + e.pressure)
  if (count(e.exposure)) traits.push('暴露 ' + e.exposure)
  return '<p>公开敌情估计 · ' + esc(traits.join(' · ')) + '</p>'
}

function input(r: Route) {
  if (typeof r.input !== 'string' || !/^[PS][LRlrDSACFH.]{1,512}$/.test(r.input)) return '—'
  // Keep the first P/S separate: an S after that prefix means soft drop.
  return r.input[0] + r.input.slice(1).replace(/(.)\1{3,}/g, run => run[0] + '×' + run.length)
}

function comparison(rows: Route[]) {
  const line = (name: string, values: (r: Route) => string, heading = false) => {
    const tag = heading ? 'th scope="col"' : 'td'
    return `<tr><th scope="row">${name}</th>${rows.map(r =>
      `<${tag}${r.selected ? ' class="winner"' : ''}>${esc(values(r))}</${heading ? 'th' : 'td'}>`).join('')}</tr>`
  }
  const numeric = (labels: Record<string, string>, signed = false) =>
    Object.entries(labels).filter(([key]) => rows.some(r => Number.isSafeInteger(r[key])))
      .map(([key, name]) => line(name, r => {
        const n = r[key]
        if (typeof n !== 'number' || !Number.isSafeInteger(n)) return '—'
        return (signed && n > 0 ? '+' : '') + n
      })).join('')
  return `<div class="route-scroll" tabindex="0" role="region" aria-label="候选比较">
    <table><thead>${line('原排序', r => '第 ' + (r.rank + 1) + ' 项', true)}</thead><tbody>
    ${rows.some(r => typeof r.input === 'string') ? line('首手输入', input) : ''}
    ${line('战术', kind)}${line('筛选', r => r.selected ? '选用' : label(vetoes, r.veto) || '可选')}
    ${numeric({ score: '原分' })}${numeric({ bonus: '常规调整', ...terms }, true)}
    ${numeric({ total: '最终分' })}</tbody><tbody>${numeric(facts)}
    ${Object.entries({ forced: '强制战术', opening: '定式', exclusive: '独立全消', topout: '顶出风险' })
      .filter(([key]) => rows.some(r => r[key] === true))
      .map(([key, name]) => line(name, r => r[key] === true ? '是' : r[key] === false ? '否' : '—')).join('')}
    </tbody></table>
  </div>`
}

export function adaptiveSummary(v: unknown, action?: string) {
  const d = read(v, action)
  if (!d) return ''
  const { first, chosen } = d
  const status = d.changed ? '改选首手' : first === chosen ? '保留首手' : '改选后续'
  const describe = (r: Route) => `第 ${r.rank + 1} 项 ${kind(r)} ${r.total} 分`
  const source = first === chosen ? '' : describe(first) + ' → '
  const advantage = Object.entries({ bonus: '常规调整', ...terms })
    .map(([key, name]) => ({ name, delta: Number.isSafeInteger(chosen[key]) && Number.isSafeInteger(first[key])
      ? Number(chosen[key]) - Number(first[key]) : 0 }))
    .filter(x => x.delta > 0 && Number.isSafeInteger(x.delta)).sort((a, b) => b.delta - a.delta)[0]
  const change = first.eligible && advantage ? ' · ' + advantage.name + '多 ' + advantage.delta + ' 分' : ''
  return `<section class="arbitration" aria-label="动态决策">
    <header><strong>${d.mode} · ${status}</strong><span>${d.reason}</span></header>
    <p>${source}${describe(chosen)}${change}</p>
    ${opponent(d.enemy)}
    <details data-panel="candidates"><summary>候选对比 · 展示 ${d.rows.length} / ${d.countAll} 项</summary>
      ${d.origin ? '<p>首选来源 · ' + d.origin + '</p>' : ''}
      <p>分项已加权。先筛选，再比较调整分和总分。下表为搜索预测，实走结果见上方裁判统计。输入中的 × 表示重复次数。</p>
      ${comparison(d.rows)}
    </details>
  </section>`
}
