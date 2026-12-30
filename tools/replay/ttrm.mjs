import { constants, openSync, fstatSync, readSync, closeSync, writeFileSync, linkSync, unlinkSync } from 'node:fs'
import { randomUUID } from 'node:crypto'
import { dirname, join } from 'node:path'
import { parseArgs } from 'node:util'
import { isMainThread, parentPort, workerData, Worker } from 'node:worker_threads'
import { MAX_TTRM_TEXT_LENGTH } from './vendor/src-js/replay/ttrm-parser.mjs'

const usage = 'node tools/replay/ttrm.mjs INPUT.ttrm [--round 1] [--out OUTPUT.json]'

function readSource(path) {
  const fd = openSync(path, constants.O_RDONLY | constants.O_NONBLOCK)
  try {
    const stat = fstatSync(fd)
    if (!stat.isFile() || stat.size > MAX_TTRM_TEXT_LENGTH) throw Error('size')
    const bytes = new Uint8Array(stat.size + 1)
    let offset = 0
    while (offset < bytes.length) {
      const read = readSync(fd, bytes, offset, bytes.length - offset)
      if (!read) break
      offset += read
    }
    if (offset !== stat.size) throw Error('size')
    return bytes.subarray(0, offset)
  } finally {
    closeSync(fd)
  }
}

function publish(path, text) {
  // A failed write never produces a valid-looking partial destination.
  const tmp = join(dirname(path), '.replay-' + randomUUID())
  const fd = openSync(tmp, 'wx', 0o600)
  try {
    writeFileSync(fd, text)
    linkSync(tmp, path)
  } finally {
    closeSync(fd)
    unlinkSync(tmp)
  }
}

async function run() {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: { round: { type: 'string', default: '1' }, out: { type: 'string' }, help: { type: 'boolean' } },
  })
  if (values.help) return console.log(usage)
  if (positionals.length !== 1 || !/^[1-9]\d*$/.test(values.round) || values.out === '') throw Error('arguments')
  const bytes = readSource(positionals[0])
  const result = await new Promise((resolve, reject) => {
    const worker = new Worker(new URL(import.meta.url), {
      workerData: { bytes, round: Number(values.round) }, transferList: [bytes.buffer],
      resourceLimits: { maxOldGenerationSizeMb: 256, maxYoungGenerationSizeMb: 32 },
    })
    const timer = setTimeout(() => {
      reject(Error('timeout'))
      worker.terminate()
    }, 25_000)
    worker.once('error', () => reject(Error('worker')))
    worker.once('message', msg => msg.error ? reject(Error(msg.error)) : resolve(msg))
    worker.once('exit', () => {
      clearTimeout(timer)
      reject(Error('worker'))
    })
  })
  if (values.out !== undefined) publish(values.out, result.text)
  console.log(JSON.stringify(result.summary))
}

if (isMainThread) {
  try {
    await run()
  } catch (error) {
    const code = error.code ?? error.message
    console.error('TTRM 导入失败', /^[a-zA-Z_]+$/.test(code) ? code : 'unknown')
    if (code === 'arguments' || code.startsWith('ERR_PARSE_ARGS')) console.error(usage)
    process.exitCode = 1
  }
} else {
  try {
    const { openReplay } = await import('./session.mjs')
    const session = openReplay(workerData.bytes, { round: workerData.round })
    while (!session.done) session.step(512)
    const ir = session.finish()
    const text = JSON.stringify(ir) + '\n'
    if (Buffer.byteLength(text) > 32 * 1024 * 1024) throw Object.assign(Error(), { stage: 'output' })
    const summary = { ...ir, players: ir.players.map(({ seat, settings, verification, terminal }) =>
      ({ seat, settings, verification, frame: terminal.frame })) }
    parentPort.postMessage({ text, summary })
  } catch (error) {
    // Parser and simulation exceptions may contain arbitrary player metadata.
    parentPort.postMessage({ error: error.stage ?? (error.code === 'ERR_MODULE_NOT_FOUND' ? 'dependencies' : 'invalid') })
  }
}
