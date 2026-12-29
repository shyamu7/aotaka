// Executed only in the temporary copy made by s2_observe.py.
import { Engine, convert, findRounds, splitFrames } from "./read";
import { Mino } from "../../src/engine/queue";
import { unpack } from "msgpackr";
import { readFileSync } from "node:fs";

const paired = process.argv.includes("--paired");

function observe(match, user, who: string, file: number) {
  const rounds = findRounds(match.replay, user.id);
  const date = new Date(match.replay.ts);
  for (const [ix, round] of rounds.entries()) {
    const cfg = convert(round, date);
    const mult = cfg.garbage.multiplier;
    if (cfg.kickTable !== "SRS+" || !cfg.misc.allowed.spin180 ||
        cfg.options.spinBonuses !== "all-mini+" || cfg.garbage.rounding !== "down" ||
        cfg.options.comboTable !== "multiplier" || !cfg.garbage.specialBonus ||
        cfg.b2b.charging.at !== 4 || cfg.b2b.charging.base !== 3 ||
        cfg.pc.b2b !== 1 || cfg.pc.garbage !== 5 || cfg.garbage.openerPhase !== 14 ||
        mult.marginTime !== 10800 || mult.increase !== .008 || mult.value !== 1) {
      throw Error("Unexpected S2 settings");
    }
    const engine = new Engine(cfg);
    const frames = splitFrames(round.replay.events);
    const stat = round.replay.results.stats;
    const queue = [engine.falling.symbol, ...engine.queue];
    engine.queue.onRepopulate(pieces => queue.push(...pieces));

    function snapshot() {
      const rows = engine.board.state.map(row => row.map(cell =>
        cell ? (cell.mino === Mino.GARBAGE ? "#" : cell.mino.toUpperCase()) : "."
      ).join(""));
      while (rows.at(-1) === "..........") rows.pop();
      return {frame: engine.frame, board: rows, incoming: engine.garbageQueue.size,
              combo: engine.stats.combo, b2b: engine.stats.b2b};
    }

    let before = snapshot(), cursor = 0, held = null, swapped = false;
    let previous = null, move = null;
    const locks = [];
    // IDs are local to this sender in this round. Use them instead of trying
    // to synchronize the two players' clocks by frame number.
    let received = [], confirmed = [], cancelled = [];
    const pending = () => engine.garbageQueue.queue.map(p =>
      [p.amount, p.confirmed ? p.frame : null, p.cid]);
    if (paired) {
      engine.events.on("garbage.receive", m => {
        received.push([engine.frame, m.amount, m.originalAmount, m.iid]);
      });
      engine.events.on("garbage.confirm", m => confirmed.push([engine.frame, m.iid, m.frame]));
      engine.events.on("garbage.cancel", m => cancelled.push(m.amount));
    }
    // Record accepted actions, not raw key presses into walls. Only attribute
    // a last turn to a spin when the lock event also classifies it as one.
    const hooks = engine as any;
    hooks.swapped = () => { swapped = true; previous = null; };
    hooks.onTurn = (amt, kick, pre) => {
      previous = {f: engine.frame, key: amt === 1 ? "C" : amt === -1 ? "A" : "F",
                  shift: kick.kick, pre};
    };
    hooks.turned = cells => { previous.post = cells; };
    hooks.onPlace = hard => {
      const visible = queue.slice(cursor, cursor + 6).join("").toUpperCase();
      if (visible.length !== 6) throw Error("Missing preview");
      const piece = engine.falling.symbol.toUpperCase();
      const expected = swapped ? (held ?? visible[1]) : visible[0];
      cursor += 1 + Number(swapped && held === null);
      const storing = swapped ? visible[0] : held;
      if (piece !== expected || storing !== (engine.held?.toUpperCase() ?? null)) {
        throw Error("Hold mismatch " + [file, ix + 1, engine.stats.pieces + 1].join("/"));
      }
      move = {...before, visible, held, swap: swapped, fr: engine.frame, hard,
              cells: engine.falling.absoluteBlocks, piece, turn: previous};
      if (paired) move.pending = pending();
      held = storing;
      previous = null;
      swapped = false;
    };
    engine.events.on("falling.lock", m => {
      const after = snapshot();
      if (!move || m.stats.pieces !== locks.length + 1) throw Error("Missing placement");
      if (paired) {
        Object.assign(move, {after_pending: pending(), received, confirmed, cancelled,
                             rises: m.garbageAdded ? m.garbageAdded.map(g => g.cid) : []});
        received = []; confirmed = []; cancelled = [];
      }
      locks.push({...move, ply: m.stats.pieces, spin: m.spin ?? "none", lines: m.lines,
                  dig: m.garbageCleared, raw: m.rawGarbage, sent: m.garbage, released: m.surge,
                  ren: m.stats.combo, btb: m.stats.b2b, pc: m.lines > 0 && after.board.length === 0,
                  risen: m.garbageAdded?.length ?? 0});
      move = null;
      before = after;
    });
    while (engine.frame < frames.length && !engine.toppedOut) engine.tick(frames[engine.frame]);
    const s = engine.stats;
    const check = [s.pieces === stat.piecesplaced, s.lines === stat.lines,
      s.garbage.attack === stat.garbage.attack, s.garbage.sent === stat.garbage.sent,
      stat.clears.allclear === locks.filter(m => m.pc).length];
    if (!check.every(Boolean)) throw Error("Round total differs " + [file, ix + 1].join("/"));
    console.log(JSON.stringify({who, file, round: ix + 1, day: date.toISOString().slice(0, 10),
                                seed: cfg.queue.seed, check, locks, final: before,
                                ...(paired ? {out: engine.toppedOut, end: engine.frame} : {})}));
  }
}

// Handles in this fixed archive. Verify the renamed account by public player ID.
const names = new Map([["turtle", "turtle"], ["icly", "icly"], ["blaarg", "blaarg"]]);
const data = readFileSync(0);
let count = 0;
for (let i = 0, size = 0; i < data.length; i += size + 4) {
  size = data.readUInt32LE(i);
  const file = data.readUInt32LE(i + 4);
  const match = unpack(data.subarray(i + 8, i + 4 + size));
  if (match.gamemode !== "league") throw Error("Expected league record");
  for (const [iPlayer, user] of match.replay.users.entries()) {
    const who = user.id === "5e9d4eec530bc13f9fdcd2c0" ? "5han" : names.get(user.username ?? user.name);
    if (!who && !paired) continue;
    observe(match, user, who ?? ("peer" + iPlayer), file);
    count++;
  }
}
if (count !== (paired ? 28 : 18)) throw Error("Unexpected number of match sides");
