import './style.css'
import './match.css'
import { editor } from './match.ts'
import { escape as esc, initialIndex, readCatalog, readReplay, validSeed, type Catalog, type Game, type Replay } from './model.ts'
import { compareView, engineView, historyView } from './pages.ts'
import { renderReplay, speeds, type Player } from './replay.ts'
import { decorateIcons, el, empty, icon, options } from './ui.ts'

const root = el('#workspace')
const games = el('#games')
const status = el('#status')
const notice = el('#notice')
const create = el<HTMLButtonElement>('#new-run')
const dialog = el<HTMLDialogElement>('#experiment')
const form = el<HTMLFormElement>('#launch')
const preferences = el<HTMLDialogElement>('#preferences')
const start = el<HTMLSelectElement>('#start')
const grid = el<HTMLInputElement>('#grid')
const gameInput = el<HTMLSelectElement>('select[name=game]')
const profileInput = el<HTMLSelectElement>('select[name=profile]')
const seedInput = el<HTMLInputElement>('[name=seed]')
const launchError = el('#launch-error')
const chooseMatch = el<HTMLButtonElement>('#choose-match')
const matchRoot = el('#match-options')
let activeMatch: ReturnType<typeof editor> | undefined
const submit = el<HTMLButtonElement>('button[type=submit]', form)

function preference(key: string, value?: string) {
  try {
    const property = 'aotaka.' + key
    if (value !== undefined) localStorage.setItem(property, value)
    return localStorage.getItem(property)
      ?? localStorage.getItem('goshawk.' + key)
      ?? localStorage.getItem('tetrisbot.' + key)
      ?? ''
  } catch {
    el('#saved').textContent = '浏览器存储不可用，当前设置仅在本页有效。'
    return value ?? ''
  }
}

let catalog: Catalog
let game: Game
let replay: Replay | undefined
let player: Player | undefined
let selected = ''
let other = ''
let pinned = ''
let position = 0
let speed = Number(preference('speed'))
let pending = false
let loading = false
let request: AbortController | undefined
const newButton = `<button class="primary" data-create>${icon('plus')}新建实验</button>`

async function api(url: string, init?: RequestInit): Promise<unknown> {
  const response = await fetch('/api/' + url, { cache: 'no-store', ...init })
  let data
  try {
    data = await response.json()
  } catch {
    throw Error('本地服务没有返回有效的 JSON。')
  }
  if (!response.ok) throw Error(String(data?.error || '请求失败，HTTP ' + response.status))
  return data
}

function message(error: unknown) {
  if (error instanceof TypeError) return '无法连接本地服务，请检查服务是否运行。'
  return error instanceof Error ? error.message : '读取失败，请重试。'
}

function chooseGame(next: Game) {
  game = next
  preference('game', game.id)
  pinned = preference('base.' + game.id)
  selected = catalog.runs.find(r => r.game === game.id)?.id ?? ''
  replay = undefined
  other = ''
  position = 0
  games.innerHTML = catalog.games.map(g =>
    `<button data-game="${esc(g.id)}" aria-pressed="${g.id === game.id}">${esc(g.name)}</button>`).join('')
}

function stop() {
  if (player) {
    position = player.index()
    player.pause()
    player = undefined
  }
  request?.abort()
}

async function refresh() {
  if (pending || loading) return
  loading = true
  create.disabled = true
  status.textContent = '连接中'
  status.className = ''
  try {
    const data = readCatalog(await api('catalog'))
    stop()
    catalog = data
    chooseGame(catalog.games.find(g => g.id === (game?.id ?? preference('game'))) ?? catalog.games[0])
    status.textContent = '本地引擎'
    status.className = 'online'
    render()
  } catch (error) {
    status.textContent = '离线'
    status.className = 'offline'
    notice.textContent = message(error)
    notice.hidden = false
    if (!catalog) root.innerHTML = empty('暂无可用数据', '请启动本地研究台服务，再刷新实验记录。', '<button data-retry>重新连接</button>')
  } finally {
    create.disabled = !catalog
    loading = false
  }
}

async function openReplay() {
  if (!selected) {
    root.innerHTML = empty('从第一局开始', game.name + ' 尚无本地记录。选择配置和种子，即可运行并复盘。', newButton)
    return
  }
  if (replay?.run.id !== selected) {
    const controller = new AbortController()
    request = controller
    root.innerHTML = '<div class="empty" role="status">正在读取回放…</div>'
    try {
      const detail = await api('runs/' + encodeURIComponent(selected), { signal: controller.signal })
      if (controller.signal.aborted) return
      const next = readReplay(detail)
      if (next.run.id !== selected || next.run.game !== game.id) throw Error('回放与选中的实验不匹配。')
      replay = next
      position = initialIndex(replay.frames.length, start.value)
    } catch (error) {
      if (!controller.signal.aborted) {
        root.innerHTML = empty('回放读取失败', message(error), '<button data-retry>重试</button><a href="#history">实验记录</a>')
      }
      return
    }
  }
  player = renderReplay(root, game, replay, position, speed, value => {
    speed = value
    preference('speed', String(value))
  })
}

function pin(id: string) {
  pinned = preference('base.' + game.id, id)
}

function render() {
  if (!catalog) return
  stop()
  notice.hidden = true
  const page = ['#history', '#compare', '#engines'].includes(location.hash) ? location.hash : '#replay'
  document.querySelectorAll<HTMLAnchorElement>('nav a').forEach(link => {
    link.ariaCurrent = link.hash === page ? 'page' : null
  })
  const runs = catalog.runs.filter(r => r.game === game.id)
  switch (page) {
    case '#history': return historyView(root, game, runs, pinned)
    case '#compare':
      return compareView(root, game, runs, pinned, other, catalog, (base, target) => {
        other = target
        pin(base)
        render()
      })
    case '#engines': return engineView(root, game, catalog, runs)
    default: void openReplay()
  }
}

function navigate(hash: string) {
  if (location.hash === hash) render()
  else location.hash = hash
  window.scrollTo(0, 0)
}

function updateDescription() {
  const selectedGame = catalog.games.find(g => g.id === gameInput.value)
  const p = selectedGame?.profiles.find(p => p.id === profileInput.value)
  el('#description').textContent = p?.description ?? '当前游戏没有可运行的配置。'
  const template = selectedGame?.profiles.find(x => x.match)
  chooseMatch.hidden = !template || !!p?.match
  chooseMatch.onclick = () => {
    if (template) {
      profileInput.value = template.id
      updateDescription()
    }
  }
  submit.disabled = !p
  launchError.hidden = true
  matchRoot.hidden = !p?.match
  matchRoot.oninput = null
  matchRoot.replaceChildren()
  dialog.classList.toggle('dual', !!p?.match)
  const errors = el('#match-errors')
  errors.hidden = !catalog.matchErrors?.length
  errors.textContent = catalog.matchErrors?.join(' · ') ?? ''
  activeMatch = p?.match ? editor(matchRoot, gameInput.value, p, submit, request =>
    api('matches/preview', { method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(request) })) : undefined
}

function updateProfiles(profile?: string) {
  const next = catalog.games.find(g => g.id === gameInput.value)!
  profileInput.innerHTML = options(next.profiles, profile)
  updateDescription()
}

function launch(profile?: string) {
  if (loading || pending || !catalog) return
  player?.pause()
  gameInput.innerHTML = options(catalog.games, game.id)
  updateProfiles(profile || replay?.run.profile)
  launchError.hidden = true
  dialog.showModal()
  dialog.scrollTop = 0
}

function setBusy(busy: boolean) {
  pending = busy
  el<HTMLFieldSetElement>('fieldset', form).disabled = busy
  form.querySelectorAll('button').forEach(b => b.disabled = busy)
  submit.textContent = busy ? '正在运行…' : '运行实验'
  form.ariaBusy = String(busy)
}

form.onsubmit = async e => {
  e.preventDefault()
  const seed = seedInput.valueAsNumber
  if (pending || !validSeed(seed)) return
  const match = activeMatch?.()
  if (activeMatch && !match) return
  const params = match ? { ...match, seed } : { game: gameInput.value, profile: profileInput.value, seed }
  setBusy(true)
  launchError.hidden = true
  try {
    const result = readReplay(await api(match ? 'matches/run' : 'runs', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(params),
    }))
    if (result.run.game !== params.game || result.run.profile !== params.profile || result.run.seed !== seed ||
        (match && match.digest !== result.run.digest)) {
      throw Error('引擎返回的实验参数与请求不符，请刷新记录。')
    }
    stop()
    catalog.runs = [result.run, ...catalog.runs.filter(r => r.id !== result.run.id)]
    chooseGame(catalog.games.find(g => g.id === result.run.game)!)
    replay = result
    position = initialIndex(result.frames.length, start.value)
    dialog.close()
    navigate('#replay')
  } catch (error) {
    launchError.textContent = message(error)
    launchError.hidden = false
    launchError.scrollIntoView({ block: 'center' })
  } finally {
    setBusy(false)
  }
}

root.onclick = e => {
  const button = (e.target as Element).closest('button')
  if (!button) return
  const { open, create, compare, pin: baseline, retry } = button.dataset
  if (open) {
    selected = open
    navigate('#replay')
  } else if (create !== undefined) launch(create)
  else if (compare) {
    other = compare
    navigate('#compare')
  } else if (baseline) {
    pin(baseline === pinned ? '' : baseline)
    root.querySelectorAll<HTMLButtonElement>('[data-pin]').forEach(b => {
      const active = b.dataset.pin === pinned
      b.ariaPressed = String(active)
      b.innerHTML = icon('pin') + (active ? '已设基准' : '设为基准')
    })
  } else if (retry !== undefined) {
    if (catalog) render()
    else void refresh()
  }
}

games.onclick = event => {
  const id = (event.target as HTMLElement).dataset.game
  if (!id || game.id === id) return
  stop()
  chooseGame(catalog.games.find(g => g.id === id)!)
  render()
  el('button[aria-pressed=true]', games).focus({ preventScroll: true })
}

decorateIcons()
if (!speeds.includes(speed)) speed = 1
start.value = ['first', 'last'].includes(preference('start')) ? preference('start') : 'middle'
start.onchange = () => { preference('start', start.value) }
grid.checked = preference('grid') !== 'off'
document.body.classList.toggle('no-grid', !grid.checked)
grid.onchange = () => {
  preference('grid', grid.checked ? 'on' : 'off')
  document.body.classList.toggle('no-grid', !grid.checked)
}
el('#settings').onclick = () => { player?.pause(); preferences.showModal() }
el('#refresh').onclick = refresh
el('#random').onclick = () => { seedInput.valueAsNumber = Math.floor(Math.random() * 2147483648) }
create.onclick = () => launch()
dialog.oncancel = event => { if (pending) event.preventDefault() }
dialog.querySelectorAll<HTMLButtonElement>('[data-close]').forEach(b => b.onclick = () => dialog.close())
gameInput.onchange = () => updateProfiles()
profileInput.onchange = updateDescription
window.onhashchange = render
document.onvisibilitychange = () => { if (document.hidden) player?.pause() }
document.onkeydown = event => {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || event.defaultPrevented ||
      preferences.open || dialog.open || !player) return
  const target = event.target as HTMLElement
  if (target.closest('input, select, textarea') || (event.key === ' ' && target.closest('a, button'))) return
  player.key(event)
}
void refresh()
