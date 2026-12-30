import { decisionEvent } from './decision.ts'
import type { Frame } from './model.ts'

const keys: Record<string, string> = {
  L: '左移', R: '右移', l: '按住左移', r: '按住右移', D: '软降', S: '软降',
  A: '左旋', C: '右旋', F: '旋转 180°', H: '硬降', '.': '等待',
}

// Only the leading S denotes Hold. Within an S2 path S means soft drop.
// Count repeated input symbols, never infer kick tests or actual displacement.
export function describe(game: string, action: string) {
  if (game === 'tgm') {
    return action.replaceAll('Hold', '暂存').replaceAll('ExtraUp', '额外上键').replaceAll('ExtraDown', '额外下键')
      .replaceAll('Up', '上键').replaceAll('Down', '下键').replaceAll('·', '空帧')
  }
  if (!['jstris', 'tetrio', 'tetrio-s1'].includes(game) || !/^[PS]/.test(action)) return action
  const result = [action[0] === 'S' ? '暂存' : '当前块']
  for (let i = 1; i < action.length;) {
    let end = i + 1
    while (action[end] === action[i]) end++
    const key = keys[action[i]] ?? action[i]
    result.push(end - i > 1 ? `${key}×${end - i}` : key)
    i = end
  }
  return result.join(' · ')
}

// A proposal may lose to another move. A selected first move does not
// establish a perfect clear, which only the lock event can confirm.
export function selectedResources(info?: Frame['diagnostic']) {
  const opening = Array.isArray(info?.selected) && info.selected.includes('opening') &&
    typeof info.opening === 'string' ? info.opening : undefined
  const hint = info?.pc_hint as { source?: unknown; selected?: unknown } | null
  return { opening, pcf: hint?.selected === true && hint.source === 'pcf' }
}

export function eventGroups(game: string, frames: Frame[]) {
  const groups = new Map<string, number[]>()
  function include(name: string, index: number) {
    if (!groups.has(name)) groups.set(name, [])
    groups.get(name)!.push(index)
  }

  frames.forEach((frame, i) => {
    include('全部动作', i)
    if (game === 'tgm' && frame.metrics.场次 && frame.metrics.局次) {
      include((frame.metrics.场次 === 1 ? '首场' : '交换后') + ' 第 ' + frame.metrics.局次 + ' 局', i)
    }
    if (frame.boards.length > 1) include('P' + frame.player, i)
    if (frame.action.startsWith(game === 'tgm' ? 'Hold' : 'S')) include('暂存', i)
    const change = decisionEvent(frame.diagnostic?.decision, frame.action)
    if (change) include(change, i)
    const resources = selectedResources(frame.diagnostic)
    if (resources.opening) include('采用定式', i)
    if (resources.pcf) include('PCF 首手', i)
    for (const metric of ['消行', '攻击', '送出', '抵消', '涨入', '全消']) {
      if (frame.metrics[metric] > 0) include(metric, i)
    }
  })
  return groups
}
