import assert from 'node:assert/strict'
import { test } from 'node:test'
import { mkdtempSync, existsSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { spawnSync } from 'node:child_process'
import attack from './vendor/two-attacks.json' with { type: 'json' }
import { inputExecutionOptions } from './vendor/src-js/replay/engine-config.mjs'
import { buildReplayIR } from './vendor/src-js/replay/ttrm-simulator.mjs'
import { openReplay, maxBytes } from './session.mjs'

const encode = value => Buffer.from(JSON.stringify(value))
const keyPair = (key, frame) => ['keydown', 'keyup'].map(type => ({ type, frame, data: { key, subframe: 0 } }))

function fixture() {
  const round = ['Alice', 'Bob'].map(id => ({
    id, username: id,
    replay: {
      frames: attack.inputs.length,
      events: attack.inputs.flatMap(keyPair),
      options: { ...inputExecutionOptions({ seed: attack.seed }), username: id },
      results: { stats: { piecesplaced: 23, lines: 9, garbage: { sent: 2 } } },
    },
  }))
  return { version: 1, gamemode: 'league', replay: { rounds: [round] } }
}

test('chunked sessions match one-shot Triangle replay including attack frames and pre-lock fields', () => {
  const value = fixture()
  const left = value.replay.rounds[0][0].replay
  left.events.push({ frame: left.frames, type: 'end', data: { options: left.options } })
  left.options = { seed: attack.seed }
  const reference = buildReplayIR(value).rounds[0]
  assert.equal(reference.status, 'ok')
  const replay = openReplay(encode(value))
  assert.deepEqual(replay.step(3), [{ frame: 3, locks: 0 }, { frame: 3, locks: 0 }])
  assert.throws(() => replay.finish(), /incomplete/)
  while (!replay.done) replay.step(7)
  const ir = replay.finish()
  assert.equal(ir.localJudgeVerified, false)
  assert.equal(ir.schema, 'aotaka.external-replay/1')
  assert.equal(ir.source.sha256.length, 64)
  assert.doesNotMatch(JSON.stringify(ir), /Alice|Bob/)
  for (const [i, p] of ir.players.entries()) {
    assert.deepEqual(p.locks, reference.players[i].locks)
    assert.deepEqual(p.visual, reference.players[i].visual)
    assert.deepEqual(p.locks.filter(l => l.attack).map(l => l.frame), attack.expectedSoloAttackLocks)
    assert.equal(p.locks.filter(l => l.usedHold).length, 7)
    assert.equal(p.locks[0].fullFieldBefore.length, 400)
  }
})

test('two locks in the same tick keep distinct boards and their order', () => {
  const value = fixture()
  const p = value.replay.rounds[0][0].replay
  p.frames = 1
  p.events = [...keyPair('hardDrop', 0), ...keyPair('hardDrop', 0)]
  p.results.stats = { piecesplaced: 2, lines: 0, garbage: { sent: 0 } }
  const session = openReplay(encode(value))
  session.step(200)
  const [a, b] = session.finish().players[0].locks
  assert.deepEqual([a.frame, a.ordinal, b.frame, b.ordinal], [0, 0, 0, 1])
  assert.deepEqual(a.fullFieldAfter, b.fullFieldBefore)
  assert.notDeepEqual(a.fullFieldBefore, b.fullFieldBefore)
})

test('cancelled and incomplete sessions cannot publish results', () => {
  const control = new AbortController()
  const replay = openReplay(encode(fixture()), { signal: control.signal })
  assert.throws(() => replay.step(Infinity), /step/)
  replay.step()
  control.abort()
  assert.throws(() => replay.step(), /cancel/)
  assert.throws(() => replay.finish(), /cancel/)
})

test('unsupported seasons, missing rules, invalid seat counts and excessive work are refused', () => {
  assert.throws(() => openReplay(Buffer.alloc(maxBytes + 1)), /size/)
  assert.throws(() => openReplay(encode(fixture()), { round: 2 }), /round/)
  for (const change of [
    (p, r) => r.pop(),
    (p, r) => { r[1].id = r[0].id },
    p => { p.options.b2bcharging = false },
    p => { delete p.options.b2bcharging },
    p => { p.options.version = 18 },
    p => { p.options.customRule = true },
    p => { p.options.handling.arr = 0.0001 },
    p => { p.frames = 72_001 },
    p => { p.events[1].data.key = 'undo' },
    p => { p.events[1] = { frame: 0, type: 'ige', data: { type: 'interaction', data: { type: 'garbage', gameid: 2, iid: 1, amt: 1e9 } } } },
  ]) {
    const value = fixture()
    const round = value.replay.rounds[0]
    change(round[0].replay, round)
    assert.throws(() => openReplay(encode(value)))
  }
})

test('CLI writes only the selected round after both aggregates match, without overwriting', t => {
  const dir = mkdtempSync(join(tmpdir(), 'aotaka-replay-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const file = join(dir, 'sample.ttrm')
  const out = join(dir, 'external.json')
  const value = fixture()
  value.replay.rounds.unshift(structuredClone(value.replay.rounds[0]))
  value.replay.rounds[0][1].replay.results.stats.garbage.sent++
  writeFileSync(file, encode(value))
  const cli = round => spawnSync(process.execPath, [
    fileURLToPath(new URL('./ttrm.mjs', import.meta.url)), file, '--round', round, '--out', out,
  ], { encoding: 'utf8' })
  assert.match(cli('1').stderr, /verify/)
  assert.equal(existsSync(out), false)
  const ok = cli('2')
  assert.equal(ok.status, 0, ok.stderr)
  const json = readFileSync(out, 'utf8')
  const ir = JSON.parse(json)
  assert.equal(ir.source.round, 2)
  assert.deepEqual(ir.source, JSON.parse(ok.stdout).source)
  assert.equal(ir.players[1].locks.length, 23)
  assert.match(cli('2').stderr, /EEXIST/)
  assert.equal(readFileSync(out, 'utf8'), json)
})

test('S2 receipt, confirmation, cancellation and actual rise keep their own clocks', () => {
  const value = fixture()
  const replay = value.replay.rounds[0][0].replay
  const ige = (iid, type, extra) => ({ frame: 28, type: 'ige',
    data: { type, data: { type: 'garbage', gameid: 2, iid, ...extra } } })
  replay.frames = 60
  replay.events = [
    ...attack.inputs.slice(0, 28).flatMap(keyPair),
    ige(1, 'interaction', { amt: 4, size: 1, ackiid: 0 }),
    ige(2, 'interaction', { amt: 2, size: 1, ackiid: 0 }),
    ige(1, 'interaction_confirm', { frame: 26 }),
    ige(2, 'interaction_confirm', { frame: 26 }),
    ...keyPair(attack.inputs[28], 28), ...keyPair('hardDrop', 49),
  ]
  replay.results.stats = { piecesplaced: 8, lines: 2, garbage: { sent: 0 } }
  const session = openReplay(encode(value))
  session.step(120)
  const { garbageEvents, terminal } = session.finish().players[0]
  assert.deepEqual(garbageEvents.map(e => [e.kind, e.frame, e.amount]), [
    ['receive', 28, 4], ['receive', 28, 2], ['confirm', 28, 0], ['confirm', 28, 0],
    ['cancel', 28, 2], ['tank', 49, 2], ['tank', 49, 2],
  ])
  assert.equal(garbageEvents[2].senderFrame, 26)
  assert.equal(terminal.garbageGauge, 0)
})
