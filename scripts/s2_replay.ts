// Run in a disposable checkout of the pinned Triangle test harness. See
// docs/tetrio-s2-tactics.md. Accept a prefix of an uncompressed tar on stdin.
import { Engine, convert, findRounds, splitFrames } from "./read";
import { unpack } from "msgpackr";
import { readFileSync } from "node:fs";

const id = "5e9d4eec530bc13f9fdcd2c0";
const input = readFileSync(0);
const summary = {
  files: 0, matches: 0, rounds: 0, pieces: 0, pc: 0, clears: 0, ren: 0,
  longRen: 0, firstTst: 0, firstTst14: 0, firstTss7: 0, followTsd14: 0,
  releases: [0, 0, 0, 0],
};
const seeds = new Set<number>();

for (let start = 0; start + 512 <= input.length;) {
  const length = parseInt(input.toString("ascii", start + 124, start + 136), 8) || 0;
  const body = start + 512;
  start = body + 512 * Math.ceil(length / 512);
  if (body + length > input.length) break;
  if (!length) continue;
  summary.files++;
  const chunk = input.subarray(body, body + length);
  if (!chunk.includes(id)) continue;
  const match = unpack(chunk);
  if (match.gamemode !== "league" || !match.replay.users.some(u => u.id === id)) continue;
  summary.matches++;
  for (const [i, round] of findRounds(match.replay, id).entries()) {
    const cfg = convert(round, new Date(match.replay.ts));
    if (seeds.has(cfg.queue.seed)) throw Error("duplicate seed");
    seeds.add(cfg.queue.seed);
    const engine = new Engine(cfg);
    const frames = splitFrames(round.replay.events);
    const record = round.replay.results.stats;
    const queue = [engine.falling.symbol, ...engine.queue];
    engine.queue.onRepopulate(pieces => queue.push(...pieces));
    const opening = [];
    let first = 0;
    let firstTss = false;
    let lifted = 0;
    engine.events.on("falling.lock", move => {
      const n = move.stats.pieces;
      lifted += move.garbageAdded?.length || 0;
      if (n <= 14) {
        // Bottom first, for comparisons before the first line clear only.
        const board = engine.board.state.map(row => row.map(c => c ? "#" : ".").join(""));
        while (board.at(-1) === "..........") board.pop();
        opening.push({ piece: move.mino, lines:move.lines, spin:move.spin,
          frame:engine.frame, board, liftedBeforeFirstClear:first ? null : lifted });
      }
      if (!move.lines) return;
      summary.clears++;
      if (move.stats.combo >= 1) summary.ren++;
      if (move.stats.combo >= 4) summary.longRen++;
      if (move.surge) summary.releases[move.lines]++;
      const full = move.mino === "t" && move.spin === "normal";
      if (!first) {
        first = n;
        if (full && move.lines === 3) {
          summary.firstTst++;
          if (n === 14) summary.firstTst14++;
        }
        if (full && n === 7 && move.lines === 1) {
          firstTss = true;
          summary.firstTss7++;
        }
      }
      if (firstTss && n === 14 && full && move.lines === 2) summary.followTsd14++;
    });
    while (engine.frame < frames.length && !engine.toppedOut) engine.tick(frames[engine.frame]);
    const s = engine.stats;
    if (s.pieces !== record.piecesplaced || s.lines !== record.lines ||
        s.garbage.attack !== record.garbage.attack || s.garbage.sent !== record.garbage.sent) {
      throw Error(`round mismatch: ${summary.files}/${i + 1}`);
    }
    summary.rounds++;
    summary.pieces += s.pieces;
    summary.pc += record.clears.allclear;
    console.log(JSON.stringify({ file:summary.files, round:i+1, first, bag:queue.slice(0,28).join(""), opening }));
  }
}
console.error(JSON.stringify(summary));
