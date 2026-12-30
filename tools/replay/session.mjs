// Offline only. The simulator retains the entire queue for replay, never policy input.
import { createHash } from 'node:crypto'
import { isDeepStrictEqual } from 'node:util'
import profile from './vendor/rulesets/tetrio-s2-v19-beta-1-5-0-observed.json' with { type: 'json' }
import { MAX_TTRM_TEXT_LENGTH, TtrmError, parseTtrm } from './vendor/src-js/replay/ttrm-parser.mjs'
import { buildEngineConfig, inputExecutionOptions } from './vendor/src-js/replay/engine-config.mjs'
import { resolveTtrmOptions } from './vendor/src-js/replay/ttrm-options.mjs'
import { createInputReplaySession } from './vendor/src-js/replay/ttrm-simulator.mjs'

export const maxBytes = MAX_TTRM_TEXT_LENGTH
const isCount = n => Number.isSafeInteger(n) && n >= 0
const fields = new Set([...Object.keys(profile.normalizedOptions), 'allowharddrop',
  ...Object.values(profile.optionRegistry.nonRuleAffecting).flat()])
const events = new Set(['start', 'full', 'end', 'keydown', 'keyup', 'ige', 'strategy', 'manual_target'])
const interactions = new Set(['target', 'targeted', 'allow_targeting', 'interaction', 'interaction_confirm', 'kev'])
const keys = new Set(['moveLeft', 'moveRight', 'softDrop', 'hardDrop', 'rotateCW', 'rotateCCW', 'rotate180', 'hold'])
const check = (ok, stage) => { if (!ok) throw new TtrmError(stage, stage) }

// Fail closed on an unrecognised rule set. In particular, the upstream
// parser's permissive defaults alone don't identify a season.
function qualify(player) {
  const { replay } = player
  const { stats } = replay.results
  check(replay.frames > 0 && replay.frames <= 72_000 && replay.events.length <= 20_000, 'size')
  check([stats.piecesplaced, stats.lines, stats.garbage?.sent].every(isCount), 'stats')
  const end = replay.events.find(e => e.type === 'end')
  const recorded = { ...end?.data?.options, ...replay.options }
  check(Object.keys(recorded).every(k => fields.has(k)) && recorded.version === 19, 'rules')
  const { options, warnings } = resolveTtrmOptions(replay)
  check(options.handling && typeof options.handling === 'object' && !Array.isArray(options.handling), 'handling')
  const reference = inputExecutionOptions({ seed: options.seed, handling: options.handling })
  for (const k of Object.keys(profile.normalizedOptions)) {
    check(Object.hasOwn(recorded, k) && isDeepStrictEqual(options[k], reference[k]), 'rules')
  }
  check(options.allowharddrop === true, 'rules')
  const opponents = new Set()
  for (const e of replay.events) {
    check(events.has(e.type), 'input')
    if (e.type === 'keydown' || e.type === 'keyup') check(keys.has(e.data.key), 'input')
    const data = e.data?.data
    if (e.type === 'ige') {
      check(interactions.has(e.data?.type), 'input')
      if (e.data.type === 'target') check(Array.isArray(data?.targets), 'targets')
      if (['interaction', 'interaction_confirm'].includes(e.data.type)) {
        check(['garbage', 'targeted'].includes(data?.type), 'input')
      }
    }
    if (data?.targets !== undefined) {
      check(Array.isArray(data.targets) && data.targets.length <= 1 && data.targets.every(isCount), 'targets')
      for (const target of data.targets) opponents.add(target)
    }
    if (data?.gameid != null) {
      check(isCount(data.gameid), 'targets')
      opponents.add(data.gameid)
    }
    if (e.type === 'ige' && data?.type === 'garbage') {
      check(isCount(data.gameid) && isCount(data.iid), 'garbage')
      if (e.data.type === 'interaction') {
        check(isCount(data.amt) && data.amt <= 1024 && data.size === 1 && isCount(data.ackiid), 'garbage')
      }
    }
  }
  check(opponents.size <= 1, 'targets')
  return { seed: options.seed, handling: buildEngineConfig(options, []).handling, optionConflicts: warnings.length }
}

// Consume a tick at a time, including the final recorded event frame. 'end'
// carries options and the verdict, never a key. Same-frame order is binding.
function cursor(player, signal) {
  const { events, frames } = player.replay
  const runtime = createInputReplaySession(player, { signal })
  let at = 0
  const done = () => at === events.length && runtime.frame >= frames
  return {
    done,
    advance() {
      if (done()) return
      const inputs = []
      while (at < events.length && events[at].frame <= runtime.frame) {
        const e = events[at++]
        if (e.frame === runtime.frame && e.type !== 'end') inputs.push(e)
      }
      runtime.tick(inputs)
    },
    progress: () => ({ frame: runtime.frame, locks: runtime.lockCount }),
    finish: () => runtime.finish(),
  }
}

export function openReplay(bytes, { round = 1, signal } = {}) {
  check(bytes instanceof Uint8Array && bytes.byteLength <= maxBytes, 'size')
  check(!signal?.aborted, 'cancel')
  const file = parseTtrm(new TextDecoder('utf-8', { fatal: true }).decode(bytes))
  const rounds = file.replay.rounds
  check(file.gamemode === 'league' && rounds.every(r => r.length === 2 && r[0].id && r[1].id && r[0].id !== r[1].id), 'mode')
  check(Number.isSafeInteger(round) && round >= 1 && round <= rounds.length, 'round')
  const players = rounds[round - 1]
  const settings = players.map(qualify)
  const cursors = players.map(p => cursor(p, signal))
  const source = {
    format: 'ttrm-v1', sha256: createHash('sha256').update(bytes).digest('hex'),
    round, rounds: rounds.length, declaredSynthetic: file.meta?.origin === 's2-bot-lab-generated',
    profile: profile.id, simulator: '@haelp/teto@4.2.7', adapter: 's2-bot-lab@21cf3aa',
  }
  const done = () => cursors.every(c => c.done())
  return {
    get done() { return done() },
    step(frames = 1) {
      check(isCount(frames) && frames > 0 && frames <= 4096, 'step')
      check(!signal?.aborted, 'cancel')
      for (let i = 0; i < frames && !done(); i++) for (const c of cursors) c.advance()
      return cursors.map(c => c.progress())
    },
    finish() {
      check(!signal?.aborted, 'cancel')
      check(done(), 'incomplete')
      const result = cursors.map((c, i) => {
        const { verification, initial, locks, terminal, visual, garbageEvents } = c.finish()
        check(verification.matched, 'verify')
        return { seat: i + 1, settings: settings[i], verification, initial, locks, garbageEvents,
          visual, terminal: { ...terminal, reason: ['winner', 'topout'].includes(terminal.reason) ? terminal.reason : null,
            alive: typeof terminal.alive === 'boolean' ? terminal.alive : null } }
      })
      return { schema: 'aotaka.external-replay/1', localJudgeVerified: false, source, players: result }
    },
  }
}
