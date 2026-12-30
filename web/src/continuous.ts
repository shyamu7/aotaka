// Diagnostics are untrusted replay inputs. Expose only typed engine values.
import { escape as esc } from './model.ts'

type Row = Record<string, unknown>
const object = (v: unknown): v is Row => !!v && typeof v === 'object' && !Array.isArray(v)
const uint = (v: unknown): v is number => Number.isSafeInteger(v) && (v as number) >= 0
const tuple = (v: unknown, n: number): v is number[] =>
  Array.isArray(v) && v.length === n && v.every(Number.isSafeInteger)
const states: Record<string, string> = {
  idle: '等待落子', started: '已启动', thinking: '正在扩图', complete: '完成', budget: '受每手预算限制',
  single_worker: '单线程', unavailable: '不可用', no_edge: '无匹配分支', no_preview: '缺少预览',
}

function ponder(value: unknown) {
  if (!object(value) || typeof value.status !== 'string' || !Object.hasOwn(states, value.status)) return ''
  const { limit, expansions, previous } = value
  const items = ['持续搜索', states[value.status]]
  if (uint(limit)) items.push(uint(expansions) ? `展开 ${expansions}/${limit}` : `预算 ${limit}`)
  if (object(previous) && uint(previous.expansions)) {
    items.push(`上次展开 ${previous.expansions}`)
    if (typeof previous.confirmed === 'boolean') items.push(previous.confirmed ? '已确认' : '未确认')
    if (typeof previous.reused === 'boolean') items.push(previous.reused ? '已复用' : '未复用')
    else if (uint(previous.reused)) items.push(`复用 ${previous.reused}`)
  }
  return '<p>' + esc(items.join(' · ')) + '</p>'
}

function fourLine(value: unknown) {
  if (!object(value)) return ''
  const { locks, samples, hits, outcomes, nodes, dpc_hits, selected, conditional } = value
  if (!uint(locks) || !uint(samples) || !uint(hits) || !uint(outcomes) || !uint(nodes) || samples > outcomes || hits > samples ||
      typeof selected !== 'boolean') return ''
  const parts = ['四行全消', `${locks} 手`, `供给总数 ${outcomes}`, `${samples === outcomes ? '全部补全' : '采样'}命中 ${hits}/${samples}`,
    `检查 ${nodes} 个节点`, uint(dpc_hits) && `DPC 命中 ${dpc_hits}`,
    conditional === true && '随新块重算', selected ? '已选首手' : '未采纳']
  return '<p>' + esc(parts.filter(Boolean).join(' · ')) + '</p>'
}

function conditioning(value: unknown) {
  if (!object(value)) return ''
  if (value.active === false) return '<p>缺少公开敌情，使用基础评价</p>'
  const { active, signals, weights, strength, reward, rows } = value
  if (active !== true || !uint(strength) || !tuple(signals, 2) || !tuple(weights, 4) ||
      !object(reward) || !Number.isSafeInteger(reward.attack) || !Number.isSafeInteger(reward.terrain) ||
      !Array.isArray(rows)) return ''
  const scaled = (n: unknown) => (Number(n) / 10000).toFixed(4)
  const summary = [`敌情条件强度 ${strength}`, `信号 ${signals.map(scaled).join(' / ')}`,
    `攻击偏移 ${scaled(reward.attack)}`, `地形偏移 ${scaled(reward.terrain)}`].join(' · ')
  const lines: string[] = []
  for (const [i, row] of rows.slice(0, 32).entries()) {
    if (!object(row) || typeof row.input !== 'string' || !tuple(row.basis, 4) ||
        ![row.base, row.delta, row.score].every(Number.isSafeInteger) ||
        Number(row.base) + Number(row.delta) !== row.score) continue
    lines.push(`#${i} ${row.input} · ${row.base} ${Number(row.delta) >= 0 ? '+' : '−'} ${Math.abs(Number(row.delta))} = ${row.score}`)
  }
  return '<p>' + esc(summary) + '</p>' + (lines.length
    ? '<details data-panel="condition"><summary>条件评分明细（最终仲裁前）</summary><pre>' +
      esc(lines.join('\n')) + '</pre></details>' : '')
}

export function continuousSummary(info: Row) {
  const resources = object(info.resources) ? info.resources : info
  return ponder(object(info.exploration) && info.exploration.ponder) +
    fourLine(resources.four_line) + conditioning(object(info.decision) && info.decision.conditioning)
}
