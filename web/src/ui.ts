import { escape as esc, type Game, type Run } from './model.ts'

const icons = {
  play: 'M7 4v16l13-8z',
  pause: 'M7 5h3v14H7z M14 5h3v14h-3z',
  prior: 'M6 5v14 M19 5v14l-10-7z',
  next: 'M18 5v14 M5 5v14l10-7z',
  plus: 'M12 5v14 M5 12h14',
  close: 'M6 6l12 12 M6 18L18 6',
  refresh: 'M20 10a8 8 0 1 0-1 7 M20 4v6h-6',
  download: 'M12 3v12 M7 10l5 5 5-5 M4 15v5h16v-5',
  check: 'M9 12l2 2 4-4 M21 12A9 9 0 1 1 3 12a9 9 0 1 1 18 0',
  settings: 'M3 7h4m4 0h10M3 17h10m4 0h4 M11 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0 M17 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0',
  arrow: 'M4 12h16 M14 6l6 6-6 6',
  compare: 'M9 4H4v16h5z M20 9h-5v11h5z',
  dice: 'M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2z M8 8h.1 M12 12h.1 M16 16h.1',
  pin: 'M7 4h10l-2 3v4l4 4H5l4-4V7z M12 15v6',
}

export function icon(name: keyof typeof icons): string {
  const fill = name === 'play' || name === 'pause' ? 'currentColor' : 'none'
  return `<svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="${fill}" stroke="currentColor"
    stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="${icons[name]}"/></svg>`
}

export function el<T extends HTMLElement = HTMLElement>(selector: string, parent: ParentNode = document): T {
  const node = parent.querySelector<T>(selector)
  if (!node) throw Error('找不到界面元素 ' + selector)
  return node
}

export function decorateIcons() {
  document.querySelectorAll<HTMLElement>('[data-icon]').forEach(button => {
    button.insertAdjacentHTML('afterbegin', icon(button.dataset.icon as keyof typeof icons))
  })
}

export function profile(game: Game, id: string): string {
  if (id === 'imported') return '导入回放'
  return game.profiles.find(p => p.id === id)?.name ?? id
}

const format = new Intl.DateTimeFormat('zh-CN', {
  year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit',
  hourCycle: 'h23',
})

export function date(created: string) {
  return format.format(new Date(created))
}

export function runtime(ms: number | null) {
  return ms === null ? '原始耗时未知' : '实际耗时 ' + number(ms) + ' ms'
}

export function number(n: number | undefined) {
  return n === undefined ? '—' : n.toLocaleString('zh-CN', { maximumSignificantDigits: 10 })
}

export function options(list: { id: string; name: string }[], selected?: string) {
  return list.map(o => `<option value="${esc(o.id)}" ${o.id === selected ? 'selected' : ''}>${esc(o.name)}</option>`).join('')
}

export function badge(r: Run) {
  return r.verified ? `<span class="verified">${icon('check')}已复验</span>` : '<span class="unchecked">未复验</span>'
}

export function download(r: Run) {
  return `<a class="icon-only" aria-label="下载原始回放" title="下载原始回放" href="/api/runs/${encodeURIComponent(r.id)}/replay" download>${icon('download')}</a>`
}

export function empty(title: string, message: string, action = '') {
  return `<div class="empty"><img src="/mark.svg" width="52" height="52" alt=""><h2>${esc(title)}</h2><p>${esc(message)}</p>${action}</div>`
}
