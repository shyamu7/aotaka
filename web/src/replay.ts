import { archived, diagnostic } from './match.ts'
import { describe, eventGroups } from './analysis.ts'
import { clock, escape as esc, indexAt, type Frame, type Game, type Replay } from './model.ts'
import { badge, date, download, el, empty, icon, number, options, profile, runtime } from './ui.ts'

export const speeds = [0.25, 0.5, 1, 2, 4, 8]
const shapes: Record<string, string[]> = {
  I: ['IIII'], J: ['J..', 'JJJ'], L: ['..L', 'LLL'], O: ['OO', 'OO'],
  S: ['.SS', 'SS.'], T: ['.T.', 'TTT'], Z: ['ZZ.', '.ZZ'],
}

function piece(name: string) {
  if (!Object.hasOwn(shapes, name)) return esc(name || '—')
  return `<span class="piece" role="img" aria-label="${name}">${shapes[name].map(row =>
    `<span>${[...row].map(c => `<i class="${c === '.' ? '' : c}"></i>`).join('')}</span>`).join('')}</span>`
}

// Both curves use the state *after* each recorded event, including equal times.
// Count only the 20 visible rows. Off-screen cells cannot be inferred from a board.
export function heights(frames: Frame[], seat: number) {
  return frames.map(f => {
    const row = f.boards[seat].findIndex(line => line !== '..........')
    return row === -1 ? 0 : 20 - row
  })
}

function chart(series: number[][]) {
  const paths = series.map((values, i) => {
    const points = values.map((v, j) => `${j},${20 - v}`).join(' ')
    return `<polyline class="p${i + 1}" points="${points}" vector-effect="non-scaling-stroke"/>`
  }).join('')
  return `<div class="chart">
    <div class="axis"><span>20</span><span>10</span><span>0</span></div>
    <div class="plot">
      <svg aria-hidden="true" viewBox="0 0 ${Math.max(1, series[0].length - 1)} 20" preserveAspectRatio="none">${paths}</svg>
      <div id="cursor"></div>
      <input aria-label="按可见堆高定位回放" id="chart-seek" type="range" min="0" max="${series[0].length - 1}">
    </div>
  </div>`
}

function board(seat: number) {
  return `<section class="seat p${seat + 1}" aria-label="P${seat + 1}">
    <header><b>P${seat + 1}</b><span title="只计棋盘可见的 20 行">可见堆高 <strong></strong></span></header>
    <div class="field" role="img">${'<i></i>'.repeat(200)}</div>
  </section>`
}

export interface Player {
  pause(): void
  key(event: KeyboardEvent): void
  index(): number
}

export function renderReplay(
  root: HTMLElement, game: Game, data: Replay, initial: number,
  speed: number, saveSpeed: (value: number) => void,
): Player | undefined {
  const { run, frames } = data
  const config = data.snapshotUnavailable
    ? '<p class="match-warning">配置快照丢失或发生变化，已隐藏设置与决策注释。回放和落锁帧已独立核对。</p>'
    : archived(data.match)
  if (!frames.length) {
    root.innerHTML = empty('没有可播放的步骤', run.result, download(run)) + config
    return
  }
  const series = frames[0].boards.map((_, seat) => heights(frames, seat))
  const groups = eventGroups(game.id, frames)
  const groupOptions = Array.from(groups, ([id, list]) => ({ id, name: id + ' · ' + list.length }))
  const last = frames.length - 1
  const speedOptions = speeds.map(s => ({ id: String(s), name: s + '×' }))
  const legend = series.map((_, i) => `<span class="p${i + 1}">P${i + 1}</span>`).join('')
  root.innerHTML = `<div class="studio">
    <section class="screen">
      <header class="strip">
        <h1>${esc(profile(game, run.profile))}</h1><span class="seed-tag">种子 ${run.seed}</span>
        ${badge(run)}${download(run)}
      </header>
      <div class="boards ${series.length === 1 ? 'single' : ''}">
        ${series.map((_, i) => board(i)).join('')}
      </div>
      <div class="transport">
        <input type="range" id="seek" aria-label="回放进度" min="0" max="${last}">
        <div class="controls">
          <button id="previous" aria-label="上一步" title="上一步 (←)">${icon('prior')}</button>
          <button id="play" aria-label="播放" title="播放 (空格)">${icon('play')}</button>
          <button id="next" aria-label="下一步" title="下一步 (→)">${icon('next')}</button>
          <span class="clock" title="模拟时刻 / 最后一步"><time></time><span> / ${clock(frames[last].timeMs)}</span></span>
          <span class="counter"></span>
          <select id="speed" aria-label="回放速度">${options(speedOptions, String(speed))}</select>
        </div>
      </div>
    </section>
    <aside class="analysis">
      <section class="panel details">
        <header><h2>决策分析</h2><b id="move"></b></header>
        <div id="action"></div><div id="features"></div><div id="diagnostic"></div>
      </section>
      <section class="panel trends">
        <header><h2>可见堆高</h2><div class="legend">${legend}</div></header>
        ${chart(series)}
        <div class="axis-labels"><span>第 1 步</span><span>第 ${frames.length} 步</span></div>
      </section>
      <section class="panel sequence">
        <header><h2>动作序列</h2><select id="filter" aria-label="筛选动作">${options(groupOptions)}</select></header>
        <div id="events" tabindex="0" aria-label="按模拟时间排列的动作"></div>
      </section>
    </aside>
  </div>
  ${config}
  <section class="panel summary">
    <header><h2>本局数据</h2><span>${esc(run.result)}</span>
      <button data-compare="${esc(run.id)}">${icon('compare')}对比基准</button>
    </header>
    <dl>${Object.entries(run.metrics).map(([key, value]) =>
      `<div><dt>${esc(key)}</dt><dd>${number(value)}</dd></div>`).join('')}</dl>
    <p>${date(run.created)}　·　${runtime(run.durationMs)}　·　${run.profile === 'imported' ? '复验引擎' : '引擎'} ${esc(run.engine)}</p>
  </section>`

  const seats = Array.from(root.querySelectorAll<HTMLElement>('.seat'), seat => ({
    seat,
    board: el('.field', seat),
    cells: seat.querySelectorAll('i'),
    value: el('strong', seat),
  }))
  const seek = el<HTMLInputElement>('#seek')
  const scrub = el<HTMLInputElement>('#chart-seek')
  const play = el<HTMLButtonElement>('#play')
  const previous = el<HTMLButtonElement>('#previous')
  const next = el<HTMLButtonElement>('#next')
  const rate = el<HTMLSelectElement>('#speed')
  const events = el('#events')
  const filter = el<HTMLSelectElement>('#filter')
  let current: HTMLElement | undefined

  function markStep() {
    if (current) current.ariaCurrent = null
    current = undefined
    const row = events.querySelector<HTMLElement>(`[data-index="${index}"]`)
    if (row) {
      current = row
      row.ariaCurrent = 'true'
      events.scrollTop = row.offsetTop - (events.clientHeight - row.offsetHeight) / 2
    }
  }

  function filterEvents() {
    const selected = groups.get(filter.value)!
    events.innerHTML = selected.map(i => {
      const f = frames[i]
      return `<button data-index="${i}" title="${esc(describe(game.id, f.action))}">
        <span>${f.step}</span><span class="p${f.player}">P${f.player}</span>
        ${piece(f.piece)}<code>${esc(f.action)}</code><time>${clock(f.timeMs)}</time></button>`
    }).join('')
    if (index >= 0) {
      jump(selected.find(i => i >= index) ?? selected[0])
      markStep()
    }
  }
  filter.onchange = filterEvents
  events.onclick = e => {
    const row = (e.target as Element).closest('button')
    if (row) jump(Number(row.dataset.index))
  }
  events.onwheel = pause

  let index = -1
  let request = 0
  let start = 0

  function show(position: number) {
    const i = Math.min(last, Math.max(0, position))
    if (i === index) return
    index = i
    const frame = frames[i]
    const progress = 100 * i / Math.max(1, last) + '%'
    seek.value = scrub.value = String(i)
    seek.style.setProperty('--progress', progress)
    el('#cursor').style.left = progress
    el('time', root).textContent = clock(frame.timeMs)
    el('.counter', root).textContent = `${frame.step} / ${frames.length} 步`
    seek.ariaValueText = scrub.ariaValueText = `第 ${frame.step} 步，${clock(frame.timeMs)}`
    previous.disabled = i === 0
    next.disabled = i === last
    for (const [s, { seat, board, cells, value }] of seats.entries()) {
      const height = series[s][i]
      seat.classList.toggle('active', s + 1 === frame.player)
      value.textContent = String(height)
      board.ariaLabel = `P${s + 1} 第 ${frame.step} 步，可见堆高 ${height} 行`
      const blocks = frame.boards[s].join('')
      for (let j = 0; j < cells.length; j++) {
        const cl = blocks[j] === '.' ? '' : blocks[j]
        if (cells[j].className !== cl) cells[j].className = cl
      }
    }
    el('#move').textContent = `第 ${frame.step} 步`
    el('#action').innerHTML = `<span class="p${frame.player}">P${frame.player}</span>${piece(frame.piece)}
      <div tabindex="0"><span>${esc(describe(game.id, frame.action) || '—')}</span>
      <code>${esc(frame.action)}</code></div>`
    el('#features').innerHTML = Object.entries(frame.metrics).map(([key, value]) =>
      `<span>${esc(key)}<strong>${number(value)}</strong></span>`).join('')
    const notes = el('#diagnostic')
    const expanded = new Set(Array.from(notes.querySelectorAll<HTMLDetailsElement>('details[open]'), d => d.dataset.panel))
    notes.innerHTML = diagnostic(frame.diagnostic, frame.action)
    for (const panel of notes.querySelectorAll<HTMLDetailsElement>('details')) {
      panel.open = expanded.has(panel.dataset.panel)
    }
    markStep()
  }

  function controls(playing: boolean) {
    const label = playing ? '暂停' : index === last ? '重新播放' : '播放'
    play.ariaLabel = label
    play.title = label + ' (空格)'
    play.innerHTML = icon(playing ? 'pause' : 'play')
  }

  function pause() {
    cancelAnimationFrame(request)
    request = 0
    controls(false)
  }

  function tick(now: number) {
    show(Math.max(index, indexAt(frames, (now - start) * speed)))
    if (index >= last) pause()
    else request = requestAnimationFrame(tick)
  }

  function toggle() {
    if (request) return pause()
    if (index >= last) show(0)
    start = performance.now() - frames[index].timeMs / speed
    controls(true)
    request = requestAnimationFrame(tick)
  }

  function jump(to: number) {
    show(to)
    pause()
  }

  previous.onclick = () => jump(index - 1)
  next.onclick = () => jump(index + 1)
  play.onclick = toggle
  for (const control of [seek, scrub]) {
    control.onpointerdown = pause
    control.oninput = () => jump(control.valueAsNumber)
  }
  rate.onchange = () => {
    const now = performance.now()
    const elapsed = (now - start) * speed
    speed = Number(rate.value)
    start = now - elapsed / speed
    saveSpeed(speed)
  }
  filterEvents()
  jump(initial)
  play.disabled = seek.disabled = scrub.disabled = last === 0
  return {
    pause,
    index: () => index,
    key(event: KeyboardEvent) {
      if (event.key === 'ArrowRight') jump(index + 1)
      else if (event.key === 'ArrowLeft') jump(index - 1)
      else if (event.key === 'Home') jump(0)
      else if (event.key === 'End') jump(last)
      else if (event.key === ' ' && last > 0) toggle()
      else return
      event.preventDefault()
    },
  }
}
