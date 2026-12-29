// Run beside the pinned Triangle test/engine/read.ts with Bun, after
// s2-replay. See docs/tetrio-s2-vs.md. No account or client is needed.
import { Engine, convert } from "./read";
import { Mino } from "../../src/engine/queue";
import { readFileSync } from "node:fs";

const keys = {
  A: "rotateCCW", C: "rotateCW", F: "rotate180", L: "moveLeft", R: "moveRight",
  S: "softDrop", H: "hardDrop",
} as const;
const cells = (blocks: number[][]) => blocks.map(b => b.join(",")).sort().join(";");
const spins = { None: "none", Mini: "mini", Full: "normal" };
type Action = { start: number, input: string, board: number[], side: number, ply: number };
type Lock = {
  frame: number, side: number, lines: number, combo: number | null, dig: number,
  input: string, cells: number[][], spin: keyof typeof spins,
  piece: "I" | "O" | "T" | "S" | "Z" | "J" | "L",
};

// Isolate each move. The logged field already includes earlier garbage.
// Start after the optional one-frame Hold, without carrying DAS or IRS.
function replay(a: Action, m: Lock, lastClear: boolean) {
  const cfg = convert(
    { replay: { options: { seed: 42 } }, opponents: [2] } as Parameters<typeof convert>[0],
    new Date("2026-09-01"),
  );
  const engine = new Engine(cfg);
  let frame = a.start + Number(a.input[0] === "S");
  // Triangle increments engine.frame *before* gravity. Use the same
  // external tick for both engines and advance only after tick returns.
  engine.dynamic.gravity.get = () => Math.min(20, 0.02 + Math.max(0, frame - 7200) * 0.0035 / 60);
  for (const [x, col] of a.board.entries()) {
    for (let y = 0; y < 40; y++) {
      if (Math.floor(col / 2 ** y) % 2) {
        engine.board.state[y][x] = { mino: Mino.GARBAGE, connections: 0 };
      }
    }
  }
  engine.lastWasClear = lastClear;
  engine.initiatePiece(Mino[m.piece]);
  const result: { cells: string, frame: number, spin: string }[] = [];
  engine.events.on("falling.lock.pre", () => {
    result.push({
      cells: cells(engine.falling.absoluteBlocks),
      frame: frame + 1,
      spin: engine.lastSpin || "none",
    });
  });
  let down: typeof keys[keyof typeof keys] | undefined;
  let previous = "";
  for (const key of a.input.slice(1)) {
    const next = keys[key.toUpperCase() as keyof typeof keys];
    if (!next && key !== ".") throw new Error("unknown command");
    // Rr is a released tap followed by a fresh hold. Only rr carries DAS.
    const held = (key === "l" || key === "r") && previous === key;
    const events: Parameters<Engine["tick"]>[0] = [];
    if (down && !held) {
      events.push({ frame: engine.frame, type: "keyup", data: { key: down, subframe: 0 } });
    }
    if (next && !held) {
      events.push({ frame: engine.frame, type: "keydown", data: { key: next, subframe: 0 } });
    }
    down = next;
    previous = key;
    engine.tick(events);
    frame++;
    if (result.length) break;
  }
  return result[0] ?? null;
}

const args = process.argv.slice(2);
const style = args[0] === "--style" ? args.splice(0, 2)[1] : undefined;
if (!args.length) throw new Error("expected [--style NAME] replay.json ...");
let locks = 0, useful = 0, differences = 0, usefulDifferences = 0;
for (const file of args) {
  const log = JSON.parse(readFileSync(file, "utf8"));
  if (!["s2-local-v1", "s2-local-v2"].includes(log.format)) throw new Error("unknown clock");
  const seats = [0, 1].map(s => (log.events as Lock[]).filter(m => m.side === s));
  for (const [index, a] of (log.actions as Action[]).entries()) {
    if (style && log.settings.styles[a.side] !== style) continue;
    const moves = seats[a.side], m = moves[a.ply - 1];
    if (!m) continue; // No lock evidence for commands still in flight.
    if (a.input !== m.input) throw new Error("inconsistent action");
    const actual = replay(a, m, a.ply > 1 && moves[a.ply - 2].lines > 0);
    const expected = { cells: cells(m.cells), frame: m.frame, spin: spins[m.spin] };
    const helps = m.spin !== "None" && (m.dig > 0 || (m.combo ?? 0) > 0);
    locks++;
    useful += Number(helps);
    if (!actual || actual.cells !== expected.cells ||
        actual.frame !== expected.frame || actual.spin !== expected.spin) {
      if (differences < 8) console.error(JSON.stringify({ file, index, expected, actual }));
      differences++;
      usefulDifferences += Number(helps);
    }
  }
}
console.log(JSON.stringify({ files: args.length, locks, useful, differences, usefulDifferences }));
if (differences || !locks) process.exitCode = 1;
