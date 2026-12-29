export interface Profile {
  id: string
  name: string
  description: string
}

export interface Game {
  id: string
  name: string
  profiles: Profile[]
}

export type Metrics = Record<string, number>

export interface Run {
  id: string
  game: string
  profile: string
  seed: number | string
  created: string
  durationMs: number | null
  steps: number
  result: string
  metrics: Metrics
  engine: string
  verified: boolean
}

export interface Frame {
  step: number
  timeMs: number
  player: number
  piece: string
  action: string
  boards: string[][]
  metrics: Metrics
}

export interface Benchmark {
  id: string
  title: string
  game: string
  engine: string
  metrics: Metrics
}

export interface Catalog {
  reports?: Benchmark[]
  version: string
  engine: string
  games: Game[]
  runs: Run[]
}

export interface Replay {
  run: Run
  frames: Frame[]
}

const object = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value)
const validId = (value: unknown): value is string =>
  typeof value === 'string' && /^[\w.-]+$/.test(value) && !/^\.{1,2}$/.test(value)
const metrics = (m: unknown): m is Metrics => object(m) && Object.values(m).every(Number.isFinite)
const nonnegative = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n) && n >= 0

export function validSeed(n: unknown): n is number {
  return nonnegative(n) && Number.isInteger(n) && n <= 2147483647
}

// Imported recordings can contain the full unsigned 64-bit supply seed.
function recordedSeed(n: unknown): boolean {
  return validSeed(n) || (typeof n === 'string' && /^[0-9]{1,20}$/.test(n)
    && BigInt(n) <= 18446744073709551615n)
}

function validRun(r: unknown): r is Run {
  return object(r) && validId(r.id) && typeof r.game === 'string' && typeof r.profile === 'string' &&
    (r.profile === 'imported' ? recordedSeed(r.seed) && r.durationMs === null
      : validSeed(r.seed) && nonnegative(r.durationMs)) && nonnegative(r.steps) &&
    typeof r.created === 'string' && Number.isFinite(Date.parse(r.created)) &&
    typeof r.result === 'string' && metrics(r.metrics) &&
    typeof r.engine === 'string' && typeof r.verified === 'boolean'
}

export function readCatalog(data: unknown): Catalog {
  if (!object(data) || typeof data.version !== 'string' || typeof data.engine !== 'string' ||
      !Array.isArray(data.games) || !data.games.length ||
      !data.games.every(g => object(g) && validId(g.id) && typeof g.name === 'string' &&
        Array.isArray(g.profiles) && g.profiles.every(p => object(p) && typeof p.id === 'string' &&
          typeof p.name === 'string' && typeof p.description === 'string')) ||
      (data.reports !== undefined && (!Array.isArray(data.reports) || !data.reports.every(r =>
        object(r) && validId(r.id) && typeof r.title === 'string' && typeof r.game === 'string' &&
        typeof r.engine === 'string' && metrics(r.metrics)))) ||
      !Array.isArray(data.runs) || !data.runs.every(validRun)) {
    throw Error('实验目录格式异常，请检查服务与前端版本。')
  }
  return data as unknown as Catalog
}

export function readReplay(data: unknown): Replay {
  if (!object(data) || !validRun(data.run) || !Array.isArray(data.frames)) {
    throw Error('无法解析实验记录。')
  }
  let previous = -1
  let count = 0
  for (const f of data.frames) {
    count++
    if (!object(f) || f.step !== count || !nonnegative(f.timeMs) || f.timeMs < previous ||
        typeof f.piece !== 'string' || typeof f.action !== 'string' || !metrics(f.metrics) ||
        !Array.isArray(f.boards) || ![1, 2].includes(f.boards.length) ||
        f.boards.length !== data.frames[0].boards.length ||
        (f.player !== 1 && !(f.player === 2 && f.boards.length === 2)) ||
        !f.boards.every(b => Array.isArray(b) && b.length === 20 &&
          b.every(row => typeof row === 'string' && /^[.IJLOSTZG]{10}$/.test(row)))) {
      throw Error('回放第 ' + count + ' 步的时间、棋盘或动作格式异常。')
    }
    previous = f.timeMs
  }
  if (data.run.steps !== count) throw Error('回放长度与实验摘要不一致。')
  return { run: data.run, frames: data.frames }
}

export function initialIndex(count: number, start: string): number {
  if (!count || start === 'first') return 0
  return start === 'last' ? count - 1 : Math.floor(count / 2)
}

// Playback follows the simulation clock. Manual step controls address every
// event, including two seats settling at exactly the same instant.
export function indexAt(frames: Frame[], ms: number): number {
  let low = 0
  let high = frames.length
  while (low < high) {
    const mid = Math.floor((low + high) / 2)
    if (frames[mid].timeMs <= ms) low = mid + 1
    else high = mid
  }
  return Math.max(0, low - 1)
}

export function clock(ms: number): string {
  const pad = (n: number) => String(Math.floor(n)).padStart(2, '0')
  return pad(ms / 60000) + ':' + pad((ms / 1000) % 60) + '.' + pad((ms / 10) % 100)
}

// Keep comparisons within a ruleset. A stale preference must never silently
// select an experiment from a different game.
export function comparison(runs: Run[], game: string, reference: string, challenger: string) {
  const list = runs.filter(r => r.game === game)
  const base = list.find(r => r.id === reference) ?? list.at(-1)
  const other = list.find(r => r.id === challenger && r !== base) ?? list.find(r => r !== base)
  return { base, other }
}

export function differences(a: Metrics, b: Metrics) {
  const keys = new Set([...Object.keys(a), ...Object.keys(b)])
  return [...keys].map(key => {
    const left = Object.hasOwn(a, key) ? a[key] : undefined
    const right = Object.hasOwn(b, key) ? b[key] : undefined
    const delta = left === undefined || right === undefined ? null : right - left
    return { key, left, right, delta }
  })
}

export function escape(value: string | number): string {
  return String(value).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;').replaceAll("'", '&#39;')
}
