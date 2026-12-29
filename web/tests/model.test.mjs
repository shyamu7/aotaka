import assert from 'node:assert/strict'
import test from 'node:test'
import { describe, eventGroups } from '../src/analysis.ts'
import {
  clock, comparison, differences, escape, indexAt, initialIndex, readCatalog, readReplay, validSeed,
} from '../src/model.ts'
import { heights } from '../src/replay.ts'

const game = { id: 'jstris', name: 'Jstris', profiles: [{ id: 'beam', name: 'Beam', description: '2 PPS' }] }
const run = {
  id: 'run-1', game: game.id, profile: 'beam', seed: 42, created: '2026-12-29T00:00:00Z',
  durationMs: 82, steps: 3, result: 'P1', metrics: { P1消行: 3 }, engine: 'engine', verified: true,
}
const empty = Array(20).fill('..........')
const frames = [500, 500, 1000].map((timeMs, index) => ({
  step: index + 1, timeMs, piece: 'T', player: (index % 2) + 1, action: 'L',
  boards: [empty.slice(0, -index - 1).concat(Array(index + 1).fill('.....TTT..')), empty],
  metrics: { 堆高: index + 1 },
}))

test('keeps empty collections distinct from malformed data', () => {
  const catalog = { version: '0.1', engine: 'test', games: [game], runs: [] }
  assert.deepEqual(readCatalog(catalog), catalog)
  assert.throws(() => readCatalog({ ...catalog, games: [] }), /目录/)
  assert.throws(() => readCatalog({ ...catalog, runs: [{ ...run, id: '../play' }] }), /目录/)
  assert.throws(() => readCatalog({ ...catalog, runs: [{ ...run, id: '..' }] }), /目录/)
  assert.deepEqual(readReplay({ run: { ...run, steps: 0 }, frames: [] }).frames, [])
  assert.throws(() => readReplay({ run, frames: [] }), /长度/)
})

test('validates contract for two seats and a single seat', () => {
  assert.equal(readReplay({ run, frames }).frames.length, 3)
  const solo = frames.map(f => ({ ...f, player: 1, boards: [empty] }))
  assert.deepEqual(readReplay({ run: { ...run, game: 'tgm' }, frames: solo }).frames, solo)
  for (const bad of [
    { boards: [[...empty, '..........']] }, { boards: [empty, ['bad']] },
    { boards: [Array(20).fill('..<>......'), empty] },
    { boards: [empty] }, { player: 0 }, { step: 1 }, { timeMs: 400 },
    { metrics: { 堆高: NaN } }, { metrics: { 堆高: '10' } },
  ]) {
    assert.throws(() => readReplay({ run, frames: [frames[0], { ...frames[1], ...bad }] }), /第 2 步/)
  }
})

test('time lookup settles simultaneous events while retaining both recorded steps', () => {
  assert.equal(indexAt(frames, 0), 0)
  assert.equal(indexAt(frames, 500), 1)
  assert.equal(indexAt(frames, 999), 1)
  assert.equal(indexAt(frames, 1000), 2)
  assert.equal(indexAt(frames, 50000), 2)
  assert.equal(clock(61349), '01:01.34')
  assert.equal(clock(3600000), '60:00.00')
  assert.equal(initialIndex(3, 'middle'), 1)
  assert.equal(initialIndex(3, 'first'), 0)
  assert.equal(initialIndex(3, 'last'), 2)
  assert.equal(initialIndex(0, 'last'), 0)
})

test('visible height uses recorded cells, including garbage and hidden holes', () => {
  assert.deepEqual(heights(frames, 0), [1, 2, 3])
  assert.deepEqual(heights(frames, 1), [0, 0, 0])
  assert.deepEqual(heights([{ boards: [['G.........', ...empty.slice(1)]] }], 0), [20])
})

test('stale or identical references cannot cross games or compare the same run', () => {
  const second = { ...run, id: 'run-2' }
  const other = { ...run, id: 'run-3', game: 'tgm' }
  const list = [other, second, run]
  assert.deepEqual(comparison(list, 'jstris', other.id, other.id), { base: run, other: second })
  assert.deepEqual(comparison(list, 'jstris', second.id, second.id), { base: second, other: run })
  assert.equal(comparison(list, 'tgm', '', '').other, undefined)
  assert.deepEqual(differences({ A: 0, B: 10 }, { A: 1, C: 8 }), [
    { key: 'A', left: 0, right: 1, delta: 1 },
    { key: 'B', left: 10, right: undefined, delta: null },
    { key: 'C', left: undefined, right: 8, delta: null },
  ])
})

test('seed and HTML boundary cases', () => {
  for (const seed of [0, 42, 2147483647]) assert.ok(validSeed(seed))
  for (const seed of [-1, 1.5, NaN, 2147483648, '42']) assert.ok(!validSeed(seed))
  assert.equal(escape('<>&"\''), '&lt;&gt;&amp;&quot;&#39;')
})

test('decodes the S2 Hold prefix separately from an in-flight soft drop', () => {
  assert.equal(describe('jstris', 'PLLLAAFH'), '当前块 · 左移×3 · 左旋×2 · 旋转 180° · 硬降')
  assert.equal(describe('tetrio', 'SS....H'), '暂存 · 软降 · 等待×4 · 硬降')
  assert.equal(describe('tgm', 'Hold · ↶Down'), '暂存 空帧 ↶下键')
})

test('event groups refer to original steps and distinguish raw, sent and cancelled', () => {
  const groups = eventGroups('tetrio', [
    { ...frames[0], action: 'PSH', metrics: { 攻击: 2, 送出: 0, 抵消: 2 } },
    { ...frames[1], action: 'SH', metrics: { 攻击: 3, 送出: 3, 抵消: 0 } },
  ])
  assert.deepEqual(groups.get('暂存'), [1])
  assert.deepEqual(groups.get('攻击'), [0, 1])
  assert.deepEqual(groups.get('送出'), [1])
  assert.deepEqual(groups.get('抵消'), [0])
  assert.deepEqual(groups.get('P2'), [1])
})

test('only imported replays accept large decimal seeds and unknown runtime', () => {
  const imported = { ...run, profile: 'imported', seed: '18446744073709551615', durationMs: null }
  assert.equal(readReplay({ run: imported, frames }).run.seed, imported.seed)
  for (const change of [{ seed: '18446744073709551616' }, { seed: '<script>' }, { profile: 'beam' }]) {
    assert.throws(() => readReplay({ run: { ...imported, ...change }, frames }))
  }
})

test('benchmark reports carry numeric metrics and do not become individual replays', () => {
  const report = { id: '20261229T110000-000000Z', game: 'tgm', title: 'ARS', engine: 'abc', metrics: { 胜: 2 } }
  const catalog = { version: '1', engine: 'test', games: [game], runs: [], reports: [report] }
  assert.deepEqual(readCatalog(catalog).reports, [report])
  assert.throws(() => readCatalog({ ...catalog, reports: [{ ...report, metrics: { 胜: '2' } }] }))
})
